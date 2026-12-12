use chrono::Local;
use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Vec2,
};
use image::{ImageFormat, RgbaImage};
use rfd::FileDialog;

use crate::clipboard;
use crate::theme::{
    m3_card, m3_chip, m3_filled_button, m3_outlined_button, m3_tonal_button, MaterialPalette,
};
use crate::types::{apply_mosaic, CaptureOutcome, CropRect};

const MAX_TILE_HEIGHT: u32 = 2048;
const MAX_UNDO_STEPS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorTool {
    Crop,
    Mosaic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Move,
}

/// Interactive post-capture viewer and crop editor supporting arbitrarily tall images via vertical texture tiles.
pub struct CropEditor {
    original: RgbaImage,
    working: RgbaImage,
    crop: CropRect,
    tiles: Vec<(u32, TextureHandle)>,
    zoom: f32,
    fit_width: bool,
    tool: EditorTool,
    mosaic_block_size: u32,
    mosaic_drag_start: Option<Pos2>,
    mosaic_drag_curr: Option<Pos2>,
    undo_stack: Vec<RgbaImage>,
    drag_mode: DragMode,
    drag_start_pos: Pos2,
    drag_start_crop: CropRect,
    status_msg: String,
    frame_count: usize,
}

pub enum EditorAction {
    None,
    BackToHome,
}

impl CropEditor {
    pub fn from_outcome(ctx: &egui::Context, outcome: CaptureOutcome) -> Self {
        let (w, h) = outcome.image.dimensions();
        let crop = CropRect::full(w, h);
        let mut editor = Self {
            original: outcome.image.clone(),
            working: outcome.image,
            crop,
            tiles: Vec::new(),
            zoom: 1.0,
            fit_width: true,
            tool: EditorTool::Crop,
            mosaic_block_size: 14,
            mosaic_drag_start: None,
            mosaic_drag_curr: None,
            undo_stack: Vec::new(),
            drag_mode: DragMode::None,
            drag_start_pos: Pos2::ZERO,
            drag_start_crop: crop,
            status_msg: format!(
                "{} (총 {}프레임, {}×{} px)",
                outcome.stopped_reason.label_ko(),
                outcome.frame_count,
                w,
                h
            ),
            frame_count: outcome.frame_count,
        };
        editor.rebuild_tiles(ctx);
        editor
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.working.clone());
    }

    fn undo(&mut self, ctx: &egui::Context) {
        let Some(prev) = self.undo_stack.pop() else {
            return;
        };
        let prev_dims = prev.dimensions();
        let cur_dims = self.working.dimensions();
        self.working = prev;
        if prev_dims != cur_dims {
            self.crop = CropRect::full(prev_dims.0, prev_dims.1);
        } else {
            self.crop.clamp(prev_dims.0, prev_dims.1);
        }
        self.rebuild_tiles(ctx);
        self.status_msg = format!(
            "이전 작업으로 되돌렸습니다 (남은 실행 취소: {}회).",
            self.undo_stack.len()
        );
    }

    fn rebuild_tiles_in_range(&mut self, ctx: &egui::Context, y_start: u32, y_end: u32) {
        let (w, h) = self.working.dimensions();
        if w == 0 || h == 0 || self.tiles.is_empty() {
            self.rebuild_tiles(ctx);
            return;
        }

        let raw = self.working.as_raw();
        let stride = (w as usize) * 4;
        let mut tile_top = 0u32;

        for (idx, (tile_h, tex)) in self.tiles.iter_mut().enumerate() {
            let tile_bottom = tile_top + *tile_h;
            if y_end > tile_top && y_start < tile_bottom {
                let byte_start = (tile_top as usize) * stride;
                let byte_len = (*tile_h as usize) * stride;
                let slice = &raw[byte_start..byte_start + byte_len];
                let color_img =
                    ColorImage::from_rgba_unmultiplied([w as usize, *tile_h as usize], slice);
                *tex = ctx.load_texture(
                    format!("capture_tile_{idx}_{w}x{tile_h}"),
                    color_img,
                    TextureOptions::LINEAR,
                );
            }
            tile_top = tile_bottom;
        }
    }

    fn rebuild_tiles(&mut self, ctx: &egui::Context) {
        self.tiles.clear();
        let (w, h) = self.working.dimensions();
        if w == 0 || h == 0 {
            return;
        }

        let raw = self.working.as_raw();
        let stride = (w as usize) * 4;
        let mut y = 0u32;
        let mut idx = 0usize;

        while y < h {
            let tile_h = (h - y).min(MAX_TILE_HEIGHT);
            let byte_start = (y as usize) * stride;
            let byte_len = (tile_h as usize) * stride;
            let slice = &raw[byte_start..byte_start + byte_len];

            let color_img = ColorImage::from_rgba_unmultiplied([w as usize, tile_h as usize], slice);
            let tex = ctx.load_texture(
                format!("capture_tile_{idx}_{w}x{tile_h}"),
                color_img,
                TextureOptions::LINEAR,
            );
            self.tiles.push((tile_h, tex));
            y += tile_h;
            idx += 1;
        }
    }

    fn apply_crop(&mut self, ctx: &egui::Context) {
        let (w, h) = self.working.dimensions();
        self.crop.clamp(w, h);
        self.push_undo();
        let cropped = self.crop.apply_to(&self.working);
        let (cw, ch) = cropped.dimensions();
        self.working = cropped;
        self.crop = CropRect::full(cw, ch);
        self.rebuild_tiles(ctx);
        self.status_msg = format!("크롭 적용 완료: {}×{} px", cw, ch);
    }

    fn restore_original(&mut self, ctx: &egui::Context) {
        self.push_undo();
        self.working = self.original.clone();
        let (w, h) = self.working.dimensions();
        self.crop = CropRect::full(w, h);
        self.rebuild_tiles(ctx);
        self.status_msg = format!("원본 복원 완료: {}×{} px", w, h);
    }

    fn save_to_disk(&mut self) {
        let default_name = format!("scroll_capture_{}.png", Local::now().format("%Y%m%d_%H%M%S"));
        let Some(path) = FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("PNG 이미지", &["png"])
            .add_filter("JPEG 이미지", &["jpg", "jpeg"])
            .save_file()
        else {
            return;
        };

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "png".to_string());

        let result = if ext == "jpg" || ext == "jpeg" {
            let rgb = image::DynamicImage::ImageRgba8(self.working.clone()).to_rgb8();
            rgb.save_with_format(&path, ImageFormat::Jpeg)
        } else {
            self.working.save_with_format(&path, ImageFormat::Png)
        };

        match result {
            Ok(_) => {
                self.status_msg = format!("저장 완료: {}", path.display());
            }
            Err(err) => {
                self.status_msg = format!("저장 실패: {err}");
            }
        }
    }

    fn copy_to_clipboard(&mut self) {
        match clipboard::copy_image_to_clipboard(&self.working) {
            Ok(_) => {
                self.status_msg = format!(
                    "클립보드에 복사되었습니다 ({}×{} px).",
                    self.working.width(),
                    self.working.height()
                );
            }
            Err(err) => {
                self.status_msg = err;
            }
        }
    }

    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        palette: &MaterialPalette,
    ) -> EditorAction {
        let mut action = EditorAction::None;
        let (img_w, img_h) = self.working.dimensions();
        self.crop.clamp(img_w, img_h);

        // Ctrl+Z shortcut for Undo
        if !self.undo_stack.is_empty()
            && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z))
        {
            self.undo(ctx);
        }

        // Material Design 3 top toolbar card
        m3_card(ui, palette, |ui| {
            ui.horizontal_wrapped(|ui| {
                if m3_outlined_button(ui, palette, "← 새 캡처").clicked() {
                    action = EditorAction::BackToHome;
                }

                m3_chip(
                    ui,
                    palette.secondary_container,
                    palette.on_secondary_container,
                    &format!("{}×{} px ({}프레임)", img_w, img_h, self.frame_count),
                );

                ui.separator();

                // Tool selector pills: Crop vs Mosaic
                let crop_active = self.tool == EditorTool::Crop;
                let mosaic_active = self.tool == EditorTool::Mosaic;
                if crop_active {
                    let _ = m3_filled_button(ui, palette, "크롭 모드", Vec2::new(96.0, 34.0), true);
                } else if m3_outlined_button(ui, palette, "크롭 모드").clicked() {
                    self.tool = EditorTool::Crop;
                    self.mosaic_drag_start = None;
                    self.mosaic_drag_curr = None;
                }

                if mosaic_active {
                    let _ =
                        m3_filled_button(ui, palette, "모자이크 모드", Vec2::new(112.0, 34.0), true);
                } else if m3_outlined_button(ui, palette, "모자이크 모드").clicked() {
                    self.tool = EditorTool::Mosaic;
                    self.drag_mode = DragMode::None;
                }

                ui.separator();

                if self.tool == EditorTool::Crop {
                    if m3_tonal_button(ui, palette, "크롭 적용", Vec2::new(96.0, 34.0), true)
                        .clicked()
                    {
                        self.apply_crop(ctx);
                    }
                    if m3_outlined_button(ui, palette, "전체 선택").clicked() {
                        self.crop = CropRect::full(img_w, img_h);
                    }
                }

                let undo_label = if self.undo_stack.is_empty() {
                    "실행 취소".to_string()
                } else {
                    format!("실행 취소 ({})", self.undo_stack.len())
                };
                ui.add_enabled_ui(!self.undo_stack.is_empty(), |ui| {
                    if m3_outlined_button(ui, palette, &undo_label).clicked() {
                        self.undo(ctx);
                    }
                });

                if m3_outlined_button(ui, palette, "원본 복원").clicked() {
                    self.restore_original(ctx);
                }

                ui.separator();

                if m3_tonal_button(ui, palette, "클립보드 복사", Vec2::new(118.0, 34.0), true)
                    .clicked()
                {
                    self.copy_to_clipboard();
                }
                if m3_filled_button(
                    ui,
                    palette,
                    "저장 (PNG / JPG)",
                    Vec2::new(146.0, 34.0),
                    true,
                )
                .clicked()
                {
                    self.save_to_disk();
                }
            });

            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                match self.tool {
                    EditorTool::Crop => {
                        ui.label(
                            egui::RichText::new("크롭 영역")
                                .strong()
                                .color(palette.on_surface_variant),
                        );
                        let mut left = self.crop.left;
                        let mut top = self.crop.top;
                        let mut cw = self.crop.width();
                        let mut ch = self.crop.height();

                        ui.label("X");
                        if ui
                            .add(
                                egui::DragValue::new(&mut left)
                                    .range(0..=img_w.saturating_sub(1)),
                            )
                            .changed()
                        {
                            self.crop.left = left.min(img_w.saturating_sub(1));
                            self.crop.right = (self.crop.left + cw).min(img_w);
                        }

                        ui.label("Y");
                        if ui
                            .add(
                                egui::DragValue::new(&mut top).range(0..=img_h.saturating_sub(1)),
                            )
                            .changed()
                        {
                            self.crop.top = top.min(img_h.saturating_sub(1));
                            self.crop.bottom = (self.crop.top + ch).min(img_h);
                        }

                        ui.label("가로");
                        if ui
                            .add(egui::DragValue::new(&mut cw).range(1..=img_w.max(1)))
                            .changed()
                        {
                            self.crop.right = (self.crop.left + cw).min(img_w);
                        }

                        ui.label("세로");
                        if ui
                            .add(egui::DragValue::new(&mut ch).range(1..=img_h.max(1)))
                            .changed()
                        {
                            self.crop.bottom = (self.crop.top + ch).min(img_h);
                        }
                    }
                    EditorTool::Mosaic => {
                        ui.label(
                            egui::RichText::new("모자이크 블록 크기")
                                .strong()
                                .color(palette.on_surface_variant),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.mosaic_block_size, 4..=48).text("px"),
                        );
                        m3_chip(
                            ui,
                            palette.info_bg,
                            palette.info_fg,
                            "가릴 영역을 마우스로 드래그하세요 (Ctrl+Z: 실행 취소)",
                        );
                    }
                }

                ui.separator();
                ui.checkbox(&mut self.fit_width, "창 너비 맞춤");
                if m3_outlined_button(ui, palette, "100%").clicked() {
                    self.fit_width = false;
                    self.zoom = 1.0;
                }
                ui.add_enabled(
                    !self.fit_width,
                    egui::Slider::new(&mut self.zoom, 0.1..=2.0).text("배율"),
                );
            });

            if !self.status_msg.is_empty() {
                ui.add_space(6.0);
                m3_chip(ui, palette.info_bg, palette.info_fg, &self.status_msg);
            }
        });

        ui.add_space(6.0);

        // Scrollable tiled image canvas
        let avail_w = (ui.available_width() - 20.0).max(100.0);
        if self.fit_width && img_w > 0 {
            self.zoom = (avail_w / img_w as f32).clamp(0.05, 1.5);
        }
        let scale = self.zoom.max(0.05);
        let disp_w = img_w as f32 * scale;
        let disp_h = img_h as f32 * scale;

        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (canvas_rect, response) =
                    ui.allocate_exact_size(Vec2::new(disp_w, disp_h), Sense::click_and_drag());

                let painter = ui.painter_at(canvas_rect);

                // Draw vertical texture tiles
                let mut cur_y = canvas_rect.min.y;
                for (tile_h, tex) in &self.tiles {
                    let tile_disp_h = (*tile_h as f32) * scale;
                    let tile_rect = Rect::from_min_size(
                        Pos2::new(canvas_rect.min.x, cur_y),
                        Vec2::new(disp_w, tile_disp_h),
                    );
                    painter.image(
                        tex.id(),
                        tile_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    cur_y += tile_disp_h;
                }

                // Crop rectangle in screen coordinates
                let crop_screen = Rect::from_min_max(
                    Pos2::new(
                        canvas_rect.min.x + self.crop.left as f32 * scale,
                        canvas_rect.min.y + self.crop.top as f32 * scale,
                    ),
                    Pos2::new(
                        canvas_rect.min.x + self.crop.right as f32 * scale,
                        canvas_rect.min.y + self.crop.bottom as f32 * scale,
                    ),
                );

                match self.tool {
                    EditorTool::Crop => {
                        // Darken outside regions (top, bottom, left, right strips)
                        let mask_color = Color32::from_black_alpha(150);
                        if crop_screen.min.y > canvas_rect.min.y {
                            painter.rect_filled(
                                Rect::from_min_max(
                                    canvas_rect.min,
                                    Pos2::new(canvas_rect.max.x, crop_screen.min.y),
                                ),
                                CornerRadius::ZERO,
                                mask_color,
                            );
                        }
                        if crop_screen.max.y < canvas_rect.max.y {
                            painter.rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(canvas_rect.min.x, crop_screen.max.y),
                                    canvas_rect.max,
                                ),
                                CornerRadius::ZERO,
                                mask_color,
                            );
                        }
                        if crop_screen.min.x > canvas_rect.min.x {
                            painter.rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(canvas_rect.min.x, crop_screen.min.y),
                                    Pos2::new(crop_screen.min.x, crop_screen.max.y),
                                ),
                                CornerRadius::ZERO,
                                mask_color,
                            );
                        }
                        if crop_screen.max.x < canvas_rect.max.x {
                            painter.rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(crop_screen.max.x, crop_screen.min.y),
                                    Pos2::new(canvas_rect.max.x, crop_screen.max.y),
                                ),
                                CornerRadius::ZERO,
                                mask_color,
                            );
                        }

                        // Crop border and 8 resize handles
                        painter.rect_stroke(
                            crop_screen,
                            CornerRadius::ZERO,
                            Stroke::new(2.0_f32, palette.primary),
                            StrokeKind::Inside,
                        );

                        for (_, handle_pos) in handle_points(crop_screen) {
                            let hrect = Rect::from_center_size(handle_pos, Vec2::splat(11.0));
                            painter.rect_filled(hrect, CornerRadius::same(3), Color32::WHITE);
                            painter.rect_stroke(
                                hrect,
                                CornerRadius::same(3),
                                Stroke::new(1.5_f32, palette.primary),
                                StrokeKind::Outside,
                            );
                        }

                        // Pointer interaction for crop handles / moving crop rect
                        if let Some(hover_pos) = response.hover_pos() {
                            let hovered_mode = if self.drag_mode != DragMode::None {
                                self.drag_mode
                            } else {
                                hit_test_crop(hover_pos, crop_screen)
                            };
                            if let Some(icon) = cursor_for_mode(hovered_mode) {
                                ui.ctx().set_cursor_icon(icon);
                            }
                        }

                        if response.drag_started() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let mode = hit_test_crop(pos, crop_screen);
                                self.drag_mode = mode;
                                self.drag_start_pos = pos;
                                self.drag_start_crop = self.crop;
                            }
                        }

                        if response.dragged() && self.drag_mode != DragMode::None {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let dx = ((pos.x - self.drag_start_pos.x) / scale).round() as i32;
                                let dy = ((pos.y - self.drag_start_pos.y) / scale).round() as i32;
                                self.apply_drag(dx, dy, img_w, img_h);
                            }
                        }

                        if response.drag_stopped() {
                            self.drag_mode = DragMode::None;
                        }
                    }
                    EditorTool::Mosaic => {
                        if self.crop != CropRect::full(img_w, img_h) {
                            painter.rect_stroke(
                                crop_screen,
                                CornerRadius::ZERO,
                                Stroke::new(1.0_f32, Color32::from_white_alpha(130)),
                                StrokeKind::Inside,
                            );
                        }

                        if response.hovered() || self.mosaic_drag_start.is_some() {
                            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                        }

                        if response.drag_started() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                self.mosaic_drag_start = Some(pos);
                                self.mosaic_drag_curr = Some(pos);
                            }
                        }

                        if response.dragged() && self.mosaic_drag_start.is_some() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                self.mosaic_drag_curr = Some(pos);
                            }
                        }

                        if let (Some(p0), Some(p1)) =
                            (self.mosaic_drag_start, self.mosaic_drag_curr)
                        {
                            let preview_rect = Rect::from_two_pos(p0, p1).intersect(canvas_rect);
                            painter.rect_filled(
                                preview_rect,
                                CornerRadius::ZERO,
                                Color32::from_rgba_unmultiplied(255, 179, 0, 70),
                            );
                            painter.rect_stroke(
                                preview_rect,
                                CornerRadius::ZERO,
                                Stroke::new(2.0_f32, Color32::from_rgb(255, 179, 0)),
                                StrokeKind::Inside,
                            );
                        }

                        if response.drag_stopped() {
                            if let (Some(p0), Some(p1)) =
                                (self.mosaic_drag_start.take(), self.mosaic_drag_curr.take())
                            {
                                let screen_sel = Rect::from_two_pos(p0, p1).intersect(canvas_rect);
                                let left = ((screen_sel.min.x - canvas_rect.min.x) / scale)
                                    .floor()
                                    .max(0.0) as u32;
                                let top = ((screen_sel.min.y - canvas_rect.min.y) / scale)
                                    .floor()
                                    .max(0.0) as u32;
                                let right = ((screen_sel.max.x - canvas_rect.min.x) / scale)
                                    .ceil()
                                    .max(0.0) as u32;
                                let bottom = ((screen_sel.max.y - canvas_rect.min.y) / scale)
                                    .ceil()
                                    .max(0.0) as u32;

                                if right > left + 1 && bottom > top + 1 {
                                    let mut region = CropRect {
                                        left,
                                        top,
                                        right,
                                        bottom,
                                    };
                                    region.clamp(img_w, img_h);
                                    self.push_undo();
                                    apply_mosaic(
                                        &mut self.working,
                                        region,
                                        self.mosaic_block_size,
                                    );
                                    self.rebuild_tiles_in_range(ctx, region.top, region.bottom);
                                    self.status_msg = format!(
                                        "모자이크 적용 완료 ({}×{} px, 블록 {}px) · Ctrl+Z로 취소 가능",
                                        region.width(),
                                        region.height(),
                                        self.mosaic_block_size
                                    );
                                }
                            }
                        }
                    }
                }
            });

        action
    }

    fn apply_drag(&mut self, dx: i32, dy: i32, img_w: u32, img_h: u32) {
        let s = self.drag_start_crop;
        let min_size = 10i32;

        let mut l = s.left as i32;
        let mut t = s.top as i32;
        let mut r = s.right as i32;
        let mut b = s.bottom as i32;
        let max_w = img_w as i32;
        let max_h = img_h as i32;

        match self.drag_mode {
            DragMode::None => return,
            DragMode::Move => {
                let w = r - l;
                let h = b - t;
                let nl = (l + dx).clamp(0, (max_w - w).max(0));
                let nt = (t + dy).clamp(0, (max_h - h).max(0));
                l = nl;
                t = nt;
                r = nl + w;
                b = nt + h;
            }
            DragMode::Left | DragMode::TopLeft | DragMode::BottomLeft => {
                l = (l + dx).clamp(0, (r - min_size).max(0));
            }
            _ => {}
        }

        match self.drag_mode {
            DragMode::Right | DragMode::TopRight | DragMode::BottomRight => {
                r = (r + dx).clamp((l + min_size).min(max_w), max_w);
            }
            _ => {}
        }

        match self.drag_mode {
            DragMode::Top | DragMode::TopLeft | DragMode::TopRight => {
                t = (t + dy).clamp(0, (b - min_size).max(0));
            }
            _ => {}
        }

        match self.drag_mode {
            DragMode::Bottom | DragMode::BottomLeft | DragMode::BottomRight => {
                b = (b + dy).clamp((t + min_size).min(max_h), max_h);
            }
            _ => {}
        }

        self.crop = CropRect {
            left: l.max(0) as u32,
            top: t.max(0) as u32,
            right: r.max(1) as u32,
            bottom: b.max(1) as u32,
        };
        self.crop.clamp(img_w, img_h);
    }
}

fn handle_points(rect: Rect) -> [(DragMode, Pos2); 8] {
    let cx = (rect.min.x + rect.max.x) * 0.5;
    let cy = (rect.min.y + rect.max.y) * 0.5;
    [
        (DragMode::TopLeft, rect.min),
        (DragMode::Top, Pos2::new(cx, rect.min.y)),
        (DragMode::TopRight, Pos2::new(rect.max.x, rect.min.y)),
        (DragMode::Right, Pos2::new(rect.max.x, cy)),
        (DragMode::BottomRight, rect.max),
        (DragMode::Bottom, Pos2::new(cx, rect.max.y)),
        (DragMode::BottomLeft, Pos2::new(rect.min.x, rect.max.y)),
        (DragMode::Left, Pos2::new(rect.min.x, cy)),
    ]
}

fn hit_test_crop(pos: Pos2, rect: Rect) -> DragMode {
    const HANDLE_RADIUS: f32 = 10.0;
    for (mode, hpos) in handle_points(rect) {
        if pos.distance(hpos) <= HANDLE_RADIUS {
            return mode;
        }
    }

    const EDGE_TOL: f32 = 7.0;
    let in_x = pos.x >= rect.min.x - EDGE_TOL && pos.x <= rect.max.x + EDGE_TOL;
    let in_y = pos.y >= rect.min.y - EDGE_TOL && pos.y <= rect.max.y + EDGE_TOL;

    if in_x && in_y {
        let near_l = (pos.x - rect.min.x).abs() <= EDGE_TOL;
        let near_r = (pos.x - rect.max.x).abs() <= EDGE_TOL;
        let near_t = (pos.y - rect.min.y).abs() <= EDGE_TOL;
        let near_b = (pos.y - rect.max.y).abs() <= EDGE_TOL;

        return match (near_l, near_r, near_t, near_b) {
            (true, false, true, false) => DragMode::TopLeft,
            (false, true, true, false) => DragMode::TopRight,
            (true, false, false, true) => DragMode::BottomLeft,
            (false, true, false, true) => DragMode::BottomRight,
            (true, false, false, false) => DragMode::Left,
            (false, true, false, false) => DragMode::Right,
            (false, false, true, false) => DragMode::Top,
            (false, false, false, true) => DragMode::Bottom,
            _ if rect.contains(pos) => DragMode::Move,
            _ => DragMode::None,
        };
    }

    DragMode::None
}

fn cursor_for_mode(mode: DragMode) -> Option<CursorIcon> {
    match mode {
        DragMode::None => None,
        DragMode::Move => Some(CursorIcon::Grab),
        DragMode::Top | DragMode::Bottom => Some(CursorIcon::ResizeVertical),
        DragMode::Left | DragMode::Right => Some(CursorIcon::ResizeHorizontal),
        DragMode::TopLeft | DragMode::BottomRight => Some(CursorIcon::ResizeNwSe),
        DragMode::TopRight | DragMode::BottomLeft => Some(CursorIcon::ResizeNeSw),
    }
}
