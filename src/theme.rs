use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Pos2, Rect, Response,
    RichText, Sense, Shadow, Stroke, StrokeKind, TextStyle, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        }
    }

    pub fn label_ko(self) -> &'static str {
        match self {
            ThemeMode::Light => "다크 모드",
            ThemeMode::Dark => "라이트 모드",
        }
    }
}

/// Material Design 3 color tokens.
#[derive(Debug, Clone, Copy)]
pub struct MaterialPalette {
    pub background: Color32,
    pub surface_container: Color32,
    pub surface_container_low: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub info_bg: Color32,
    pub info_fg: Color32,
    pub success_bg: Color32,
    pub success_fg: Color32,
    pub card_shadow: Shadow,
}

impl MaterialPalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self {
                background: Color32::from_rgb(245, 247, 251),
                surface_container: Color32::from_rgb(255, 255, 255),
                surface_container_low: Color32::from_rgb(236, 241, 249),
                primary: Color32::from_rgb(26, 115, 232),
                on_primary: Color32::WHITE,
                primary_container: Color32::from_rgb(211, 227, 253),
                on_primary_container: Color32::from_rgb(4, 30, 73),
                secondary_container: Color32::from_rgb(227, 233, 242),
                on_secondary_container: Color32::from_rgb(29, 41, 57),
                on_surface: Color32::from_rgb(27, 27, 31),
                on_surface_variant: Color32::from_rgb(68, 71, 78),
                outline: Color32::from_rgb(203, 210, 222),
                info_bg: Color32::from_rgb(232, 240, 254),
                info_fg: Color32::from_rgb(23, 78, 166),
                success_bg: Color32::from_rgb(230, 244, 234),
                success_fg: Color32::from_rgb(19, 115, 51),
                card_shadow: Shadow {
                    offset: [0, 3],
                    blur: 10,
                    spread: 0,
                    color: Color32::from_black_alpha(18),
                },
            },
            ThemeMode::Dark => Self {
                background: Color32::from_rgb(17, 19, 24),
                surface_container: Color32::from_rgb(28, 32, 39),
                surface_container_low: Color32::from_rgb(36, 41, 50),
                primary: Color32::from_rgb(168, 199, 250),
                on_primary: Color32::from_rgb(6, 46, 111),
                primary_container: Color32::from_rgb(8, 66, 160),
                on_primary_container: Color32::from_rgb(211, 227, 253),
                secondary_container: Color32::from_rgb(51, 60, 74),
                on_secondary_container: Color32::from_rgb(220, 228, 240),
                on_surface: Color32::from_rgb(227, 227, 232),
                on_surface_variant: Color32::from_rgb(196, 199, 208),
                outline: Color32::from_rgb(65, 72, 84),
                info_bg: Color32::from_rgb(25, 47, 82),
                info_fg: Color32::from_rgb(168, 199, 250),
                success_bg: Color32::from_rgb(22, 58, 38),
                success_fg: Color32::from_rgb(129, 201, 149),
                card_shadow: Shadow {
                    offset: [0, 3],
                    blur: 12,
                    spread: 0,
                    color: Color32::from_black_alpha(90),
                },
            },
        }
    }
}

/// Applies Material Design 3 visuals, spacing, and typography to `ctx`.
pub fn apply_material_theme(ctx: &egui::Context, mode: ThemeMode) -> MaterialPalette {
    let p = MaterialPalette::for_mode(mode);

    let mut visuals = match mode {
        ThemeMode::Light => egui::Visuals::light(),
        ThemeMode::Dark => egui::Visuals::dark(),
    };

    visuals.panel_fill = p.background;
    visuals.window_fill = p.surface_container;
    visuals.faint_bg_color = p.surface_container_low;
    visuals.extreme_bg_color = p.surface_container_low;

    visuals.selection.bg_fill = p.primary_container;
    visuals.selection.stroke = Stroke::new(1.5_f32, p.primary);
    visuals.override_text_color = Some(p.on_surface);

    let radius_md = CornerRadius::same(12);
    visuals.widgets.noninteractive.corner_radius = radius_md;
    visuals.widgets.noninteractive.bg_fill = p.surface_container;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.outline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.on_surface);

    visuals.widgets.inactive.corner_radius = radius_md;
    visuals.widgets.inactive.bg_fill = p.surface_container_low;
    visuals.widgets.inactive.weak_bg_fill = p.surface_container_low;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.outline);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.on_surface);

    visuals.widgets.hovered.corner_radius = radius_md;
    visuals.widgets.hovered.bg_fill = p.secondary_container;
    visuals.widgets.hovered.weak_bg_fill = p.secondary_container;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, p.primary);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, p.on_secondary_container);

    visuals.widgets.active.corner_radius = radius_md;
    visuals.widgets.active.bg_fill = p.primary_container;
    visuals.widgets.active.weak_bg_fill = p.primary_container;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, p.on_primary_container);

    visuals.slider_trailing_fill = true;

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(16.0, 9.0);
    style.spacing.slider_width = 210.0;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );

    ctx.set_style(style);
    p
}

/// Elevated Material Design 3 surface card (16px rounded corners, subtle border & shadow).
pub fn m3_card<R>(
    ui: &mut egui::Ui,
    p: &MaterialPalette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(p.surface_container)
        .stroke(Stroke::new(1.0_f32, p.outline))
        .corner_radius(CornerRadius::same(16))
        .shadow(p.card_shadow)
        .inner_margin(Margin::same(16))
        .show(ui, add_contents)
}

/// Material 3 Filled Pill Button (primary CTA).
pub fn m3_filled_button(
    ui: &mut egui::Ui,
    p: &MaterialPalette,
    label: &str,
    min_size: Vec2,
    enabled: bool,
) -> Response {
    let btn = egui::Button::new(RichText::new(label).strong().color(p.on_primary))
        .fill(p.primary)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(20))
        .min_size(min_size);
    ui.add_enabled(enabled, btn)
}

/// Material 3 Tonal Pill Button (secondary CTA).
pub fn m3_tonal_button(
    ui: &mut egui::Ui,
    p: &MaterialPalette,
    label: &str,
    min_size: Vec2,
    enabled: bool,
) -> Response {
    let btn = egui::Button::new(RichText::new(label).strong().color(p.on_primary_container))
        .fill(p.primary_container)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(20))
        .min_size(min_size);
    ui.add_enabled(enabled, btn)
}

/// Material 3 Outlined Pill Button.
pub fn m3_outlined_button(ui: &mut egui::Ui, p: &MaterialPalette, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(p.on_surface))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, p.outline))
        .corner_radius(CornerRadius::same(20));
    ui.add(btn)
}

/// Material 3 rounded pill chip for status / hints.
pub fn m3_chip(ui: &mut egui::Ui, bg: Color32, fg: Color32, text: &str) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(13.0));
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureIcon {
    Fullscreen,
    Window,
    Region,
    Scroll,
    Repeat,
}

/// Material 3 Navigation Rail / Drawer pill item.
pub fn m3_nav_item(
    ui: &mut egui::Ui,
    p: &MaterialPalette,
    label: &str,
    selected: bool,
) -> Response {
    let fill = if selected {
        p.primary_container
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if selected {
        p.on_primary_container
    } else {
        p.on_surface
    };

    let btn = egui::Button::new(RichText::new(label).size(14.5).strong().color(text_color))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(16))
        .min_size(Vec2::new(ui.available_width(), 40.0));
    ui.add(btn)
}

/// PicPick-inspired Material 3 launcher list item with crisp vector icon badge, title, and subtitle.
pub fn m3_launcher_item(
    ui: &mut egui::Ui,
    p: &MaterialPalette,
    icon: CaptureIcon,
    title: &str,
    subtitle: &str,
    enabled: bool,
) -> Response {
    let desired_w = ui.available_width().max(260.0);
    let desired_size = Vec2::new(desired_w, 64.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired_size, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        let bg = if hovered {
            p.secondary_container
        } else {
            p.surface_container
        };
        let border = if hovered { p.primary } else { p.outline };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(14), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );

        // Icon container badge (42x42)
        let badge_rect = Rect::from_center_size(
            Pos2::new(rect.min.x + 34.0, rect.center().y),
            Vec2::splat(42.0),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(12), p.primary_container);
        draw_capture_vector_icon(painter, badge_rect, icon, p.on_primary_container, p.primary);

        // Title & Subtitle
        let text_x = rect.min.x + 68.0;
        painter.text(
            Pos2::new(text_x, rect.center().y - 9.0),
            egui::Align2::LEFT_CENTER,
            title,
            FontId::new(15.0, FontFamily::Proportional),
            if enabled {
                p.on_surface
            } else {
                p.on_surface_variant
            },
        );
        painter.text(
            Pos2::new(text_x, rect.center().y + 11.0),
            egui::Align2::LEFT_CENTER,
            subtitle,
            FontId::new(12.5, FontFamily::Proportional),
            p.on_surface_variant,
        );
    }

    response
}

fn draw_capture_vector_icon(
    painter: &egui::Painter,
    badge: Rect,
    icon: CaptureIcon,
    fg: Color32,
    accent: Color32,
) {
    let c = badge.center();
    let stroke = Stroke::new(2.0_f32, fg);
    let accent_stroke = Stroke::new(2.2_f32, accent);

    match icon {
        CaptureIcon::Fullscreen => {
            let screen = Rect::from_center_size(Pos2::new(c.x, c.y - 2.0), Vec2::new(22.0, 15.0));
            painter.rect_filled(screen, CornerRadius::same(2), accent);
            painter.rect_stroke(screen, CornerRadius::same(2), stroke, StrokeKind::Outside);
            painter.line_segment(
                [Pos2::new(c.x - 5.0, c.y + 9.0), Pos2::new(c.x + 5.0, c.y + 9.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y + 6.0), Pos2::new(c.x, c.y + 9.0)],
                stroke,
            );
        }
        CaptureIcon::Window => {
            let win = Rect::from_center_size(c, Vec2::new(22.0, 18.0));
            painter.rect_stroke(win, CornerRadius::same(3), stroke, StrokeKind::Inside);
            let bar = Rect::from_min_max(win.min, Pos2::new(win.max.x, win.min.y + 5.5));
            painter.rect_filled(bar, CornerRadius::same(2), accent);
        }
        CaptureIcon::Region => {
            let r = Rect::from_center_size(c, Vec2::new(20.0, 16.0));
            // Corner brackets
            let arm = 5.0;
            painter.line_segment([r.left_top(), Pos2::new(r.min.x + arm, r.min.y)], stroke);
            painter.line_segment([r.left_top(), Pos2::new(r.min.x, r.min.y + arm)], stroke);
            painter.line_segment([r.right_top(), Pos2::new(r.max.x - arm, r.min.y)], stroke);
            painter.line_segment([r.right_top(), Pos2::new(r.max.x, r.min.y + arm)], stroke);
            painter.line_segment([r.left_bottom(), Pos2::new(r.min.x + arm, r.max.y)], stroke);
            painter.line_segment([r.left_bottom(), Pos2::new(r.min.x, r.max.y - arm)], stroke);
            // Plus sign at bottom-right
            let px = r.max.x - 2.0;
            let py = r.max.y - 2.0;
            painter.line_segment([Pos2::new(px - 3.5, py), Pos2::new(px + 3.5, py)], accent_stroke);
            painter.line_segment([Pos2::new(px, py - 3.5), Pos2::new(px, py + 3.5)], accent_stroke);
        }
        CaptureIcon::Scroll => {
            let box_r = Rect::from_center_size(c, Vec2::new(20.0, 20.0));
            painter.rect_stroke(box_r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x, c.y - 6.0), Pos2::new(c.x, c.y + 5.0)],
                accent_stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - 4.5, c.y + 1.0), Pos2::new(c.x, c.y + 5.5)],
                accent_stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + 4.5, c.y + 1.0), Pos2::new(c.x, c.y + 5.5)],
                accent_stroke,
            );
        }
        CaptureIcon::Repeat => {
            let r = Rect::from_center_size(c, Vec2::new(20.0, 16.0));
            painter.rect_stroke(r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.circle_stroke(c, 4.5, accent_stroke);
        }
    }
}
