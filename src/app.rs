use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use eframe::egui::{
    self, ColorImage, RichText, TextureHandle, TextureOptions, Vec2, ViewportCommand,
};
use rfd::FileDialog;

use crate::capture;
use crate::editor::{CropEditor, EditorAction};
use crate::hud::CaptureHud;
use crate::overlay;
use crate::theme::{
    self, m3_card, m3_chip, m3_launcher_item, m3_nav_item, m3_outlined_button, CaptureIcon,
    MaterialPalette, ThemeMode,
};
use crate::types::{apply_mosaic, CaptureOutcome, CaptureRect, CaptureSettings, CropRect, StopReason};

enum Screen {
    Home,
    Editor(CropEditor),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HomeTab {
    Launcher,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    FullscreenCurrentMonitor,
    FullscreenAllMonitors,
    Window,
    Region,
    ScrollSelect,
    ScrollRepeat,
}

enum WorkerEvent {
    RegionSelected(CaptureRect),
    Cancelled,
    Completed(CaptureOutcome),
}

struct DocCaptureState {
    dir: PathBuf,
    step: u8,
    wait_frames: u8,
    waiting_screenshot: bool,
}

pub struct ScrollCaptureApp {
    screen: Screen,
    home_tab: HomeTab,
    region: CaptureRect,
    settings: CaptureSettings,
    auto_stop_enabled: bool,
    busy: bool,
    status_line: String,
    worker_rx: Option<Receiver<WorkerEvent>>,
    theme_mode: ThemeMode,
    palette: MaterialPalette,
    app_icon_tex: Option<TextureHandle>,
    doc_capture: Option<DocCaptureState>,
}

impl Default for ScrollCaptureApp {
    fn default() -> Self {
        let mode = ThemeMode::Light;
        Self {
            screen: Screen::Home,
            home_tab: HomeTab::Launcher,
            region: CaptureRect::default(),
            settings: CaptureSettings::default(),
            auto_stop_enabled: true,
            busy: false,
            status_line: "원하는 캡처 모드를 선택하면 완료 후 크롭·모자이크 편집기로 이동합니다."
                .to_string(),
            worker_rx: None,
            theme_mode: mode,
            palette: MaterialPalette::for_mode(mode),
            app_icon_tex: None,
            doc_capture: None,
        }
    }
}

impl ScrollCaptureApp {
    pub fn new_with_doc_capture(doc_dir: Option<PathBuf>) -> Self {
        let mut app = Self::default();
        if let Some(dir) = doc_dir {
            let _ = std::fs::create_dir_all(&dir);
            app.doc_capture = Some(DocCaptureState {
                dir,
                step: 0,
                wait_frames: 4,
                waiting_screenshot: false,
            });
        }
        app
    }
    fn ensure_icon_texture(&mut self, ctx: &egui::Context) {
        if self.app_icon_tex.is_some() {
            return;
        }
        let png_bytes = include_bytes!("../assets/app_icon.png");
        if let Ok(img) = image::load_from_memory(png_bytes) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let color_img =
                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            let tex = ctx.load_texture("app_bar_icon", color_img, TextureOptions::LINEAR);
            self.app_icon_tex = Some(tex);
        }
    }

    fn open_image_file(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let Some(path) = FileDialog::new()
            .add_filter("이미지 파일", &["png", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };

        match image::open(&path) {
            Ok(dyn_img) => {
                let rgba = dyn_img.to_rgba8();
                let outcome = CaptureOutcome {
                    image: rgba,
                    frame_count: 1,
                    stopped_reason: StopReason::SingleCapture(format!(
                        "이미지 열기 완료: {}",
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("image")
                    )),
                };
                self.screen = Screen::Editor(CropEditor::from_outcome(ctx, outcome));
            }
            Err(err) => {
                self.status_line = format!("이미지를 열지 못했습니다: {err}");
            }
        }
    }

    fn start_capture_flow(&mut self, ctx: &egui::Context, mode: CaptureMode) {
        if self.busy {
            return;
        }
        if mode == CaptureMode::ScrollRepeat && !self.region.is_valid() {
            self.status_line = "저장된 캡처 영역의 가로·세로는 최소 20px 이상이어야 합니다.".to_string();
            return;
        }

        self.busy = true;
        self.status_line = match mode {
            CaptureMode::FullscreenCurrentMonitor => "현재 모니터 전체화면 캡처 중...".to_string(),
            CaptureMode::FullscreenAllMonitors => "모든 모니터 전체화면 캡처 중...".to_string(),
            CaptureMode::Window => "캡처할 창을 선택해 주세요 (ESC: 취소)...".to_string(),
            CaptureMode::Region => "캡처할 영역을 드래그해 주세요 (ESC: 취소)...".to_string(),
            CaptureMode::ScrollSelect => "스크롤 영역 선택 오버레이를 여는 중...".to_string(),
            CaptureMode::ScrollRepeat => "지정된 범위로 스크롤 캡처를 시작합니다...".to_string(),
        };

        let mut settings = self.settings;
        if !self.auto_stop_enabled {
            settings.auto_stop_same_frames = 0;
        }
        let preset_region = self.region;
        let ctx_clone = ctx.clone();
        let main_hwnd = capture::find_app_window(crate::APP_WINDOW_TITLE);
        let current_mon_rect = capture::current_monitor_rect(main_hwnd);
        let (tx, rx) = mpsc::channel::<WorkerEvent>();
        self.worker_rx = Some(rx);

        // Hide the main window via Win32 ShowWindow so eframe/winit stays responsive to repaint wakes.
        if main_hwnd != 0 {
            capture::hide_window(main_hwnd);
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        thread::spawn(move || {
            // Wait briefly for Windows DWM to finish hiding the app window.
            thread::sleep(Duration::from_millis(220));

            let event = match mode {
                CaptureMode::FullscreenCurrentMonitor | CaptureMode::FullscreenAllMonitors => {
                    let (target_rect, label) = if mode == CaptureMode::FullscreenCurrentMonitor {
                        (current_mon_rect, "전체화면 캡처 완료 (현재 모니터)")
                    } else {
                        (
                            capture::virtual_screen_rect(),
                            "전체화면 캡처 완료 (모든 모니터)",
                        )
                    };
                    match capture::capture_rect(target_rect) {
                        Ok(image) => WorkerEvent::Completed(CaptureOutcome {
                            image,
                            frame_count: 1,
                            stopped_reason: StopReason::SingleCapture(label.to_string()),
                        }),
                        Err(err) => WorkerEvent::Completed(CaptureOutcome {
                            image: image::RgbaImage::new(1, 1),
                            frame_count: 0,
                            stopped_reason: StopReason::Error(err),
                        }),
                    }
                }
                CaptureMode::Window => {
                    let virt = capture::virtual_screen_rect();
                    let candidates = capture::enumerate_visible_windows(virt);
                    match overlay::select_window(candidates) {
                        Some((rect, title, image)) => {
                            let _ = tx.send(WorkerEvent::RegionSelected(rect));
                            WorkerEvent::Completed(CaptureOutcome {
                                image,
                                frame_count: 1,
                                stopped_reason: StopReason::SingleCapture(format!(
                                    "윈도우 캡처 완료: {title}"
                                )),
                            })
                        }
                        None => WorkerEvent::Cancelled,
                    }
                }
                CaptureMode::Region => match overlay::select_region_image() {
                    Some((rect, image)) => {
                        let _ = tx.send(WorkerEvent::RegionSelected(rect));
                        WorkerEvent::Completed(CaptureOutcome {
                            image,
                            frame_count: 1,
                            stopped_reason: StopReason::SingleCapture(
                                "영역 지정 캡처 완료".to_string(),
                            ),
                        })
                    }
                    None => WorkerEvent::Cancelled,
                },
                CaptureMode::ScrollSelect | CaptureMode::ScrollRepeat => {
                    let chosen = if mode == CaptureMode::ScrollSelect {
                        match overlay::select_region() {
                            Some(rect) => {
                                let _ = tx.send(WorkerEvent::RegionSelected(rect));
                                rect
                            }
                            None => {
                                let _ = tx.send(WorkerEvent::Cancelled);
                                if main_hwnd != 0 {
                                    capture::restore_and_focus_window(main_hwnd);
                                }
                                ctx_clone.request_repaint();
                                thread::sleep(Duration::from_millis(30));
                                ctx_clone.request_repaint();
                                return;
                            }
                        }
                    } else {
                        preset_region
                    };

                    let hud = CaptureHud::spawn();
                    let outcome = capture::run_scroll_capture(chosen, settings, |frames, height| {
                        hud.update(frames, height);
                    });
                    hud.close();
                    WorkerEvent::Completed(outcome)
                }
            };

            let _ = tx.send(event);
            if main_hwnd != 0 {
                capture::restore_and_focus_window(main_hwnd);
            }
            ctx_clone.request_repaint();
            thread::sleep(Duration::from_millis(30));
            ctx_clone.request_repaint();
        });
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        let mut completed_outcome: Option<CaptureOutcome> = None;
        let mut cancelled = false;

        if let Some(rx) = &self.worker_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    WorkerEvent::RegionSelected(rect) => {
                        self.region = rect;
                    }
                    WorkerEvent::Cancelled => {
                        cancelled = true;
                        finished = true;
                    }
                    WorkerEvent::Completed(outcome) => {
                        completed_outcome = Some(outcome);
                        finished = true;
                    }
                }
            }
        }

        if finished {
            self.worker_rx = None;
            self.busy = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();

            if cancelled {
                self.status_line = "캡처가 취소되었습니다.".to_string();
            } else if let Some(outcome) = completed_outcome {
                if outcome.frame_count == 0 {
                    self.status_line = outcome.stopped_reason.label_ko();
                } else {
                    self.status_line = outcome.stopped_reason.label_ko();
                    let editor = CropEditor::from_outcome(ctx, outcome);
                    self.screen = Screen::Editor(editor);
                }
            }
        } else if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        egui::SidePanel::left("home_nav_rail")
            .resizable(false)
            .exact_width(204.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_container)
                    .stroke(egui::Stroke::new(1.0_f32, p.outline))
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.app_icon_tex {
                        ui.image((tex.id(), Vec2::splat(34.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Win Capture Tool")
                                .size(15.5)
                                .strong()
                                .color(p.on_surface),
                        );
                        ui.label(
                            RichText::new("화면 캡처 · 크롭 · 모자이크")
                                .size(11.0)
                                .color(p.on_surface_variant),
                        );
                    });
                });

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                if m3_nav_item(ui, &p, "홈 (화면 캡처)", self.home_tab == HomeTab::Launcher)
                    .clicked()
                {
                    self.home_tab = HomeTab::Launcher;
                }
                ui.add_space(4.0);

                if m3_nav_item(ui, &p, "이미지 파일 열기", false).clicked() {
                    self.open_image_file(ctx);
                }
                ui.add_space(4.0);

                if m3_nav_item(
                    ui,
                    &p,
                    "스크롤 · 범위 설정",
                    self.home_tab == HomeTab::Settings,
                )
                .clicked()
                {
                    self.home_tab = HomeTab::Settings;
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    if m3_outlined_button(ui, &p, self.theme_mode.label_ko()).clicked() {
                        self.theme_mode = self.theme_mode.toggle();
                        self.palette = theme::apply_material_theme(ctx, self.theme_mode);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("ESC로 스크롤·오버레이 즉시 종료")
                            .size(11.5)
                            .color(p.on_surface_variant),
                    );
                });
            });
    }

    fn render_launcher(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = self.palette;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    RichText::new("원하는 작업을 선택하세요.")
                        .size(24.0)
                        .strong()
                        .color(p.on_surface),
                );
                ui.add_space(14.0);

                ui.label(
                    RichText::new("화면 캡처 도구")
                        .size(16.0)
                        .strong()
                        .color(p.primary),
                );
                ui.add_space(8.0);

                let monitors = capture::monitor_count();
                if monitors > 1 {
                    if m3_launcher_item(
                        ui,
                        &p,
                        CaptureIcon::Fullscreen,
                        "전체화면 캡처 (현재 모니터)",
                        "현재 앱이 위치한 모니터의 전체 화면만 캡처하여 편집기로 엽니다.",
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_capture_flow(ctx, CaptureMode::FullscreenCurrentMonitor);
                    }
                    ui.add_space(8.0);

                    if m3_launcher_item(
                        ui,
                        &p,
                        CaptureIcon::Fullscreen,
                        "전체화면 캡처 (모든 모니터)",
                        "연결된 모든 모니터의 전체 화면을 한 번에 캡처합니다.",
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_capture_flow(ctx, CaptureMode::FullscreenAllMonitors);
                    }
                } else if m3_launcher_item(
                    ui,
                    &p,
                    CaptureIcon::Fullscreen,
                    "전체화면 캡처하기",
                    "현재 모니터 화면 전체를 즉시 캡처하여 크롭·모자이크 편집기로 엽니다.",
                    !self.busy,
                )
                .clicked()
                {
                    self.start_capture_flow(ctx, CaptureMode::FullscreenCurrentMonitor);
                }
                ui.add_space(8.0);

                if m3_launcher_item(
                    ui,
                    &p,
                    CaptureIcon::Window,
                    "윈도우 캡처",
                    "마우스를 올린 창을 자동 인식해 하이라이트하고 클릭으로 깔끔하게 캡처합니다.",
                    !self.busy,
                )
                .clicked()
                {
                    self.start_capture_flow(ctx, CaptureMode::Window);
                }
                ui.add_space(8.0);

                if m3_launcher_item(
                    ui,
                    &p,
                    CaptureIcon::Region,
                    "영역을 지정하여 캡처",
                    "드래그로 원하는 가로·세로 사각 영역만 즉시 캡처합니다.",
                    !self.busy,
                )
                .clicked()
                {
                    self.start_capture_flow(ctx, CaptureMode::Region);
                }
                ui.add_space(8.0);

                if m3_launcher_item(
                    ui,
                    &p,
                    CaptureIcon::Scroll,
                    "자동 스크롤 캡처",
                    "가로·세로 범위를 지정해 자동 스크롤하며 이어붙입니다 (진행 중 ESC로 종료).",
                    !self.busy,
                )
                .clicked()
                {
                    self.start_capture_flow(ctx, CaptureMode::ScrollSelect);
                }
                ui.add_space(8.0);

                let repeat_sub = format!(
                    "저장된 범위 ({}, {} / {}×{} px)로 바로 스크롤 캡처를 반복합니다.",
                    self.region.x, self.region.y, self.region.width, self.region.height
                );
                if m3_launcher_item(
                    ui,
                    &p,
                    CaptureIcon::Repeat,
                    "마지막 범위로 스크롤 캡처",
                    &repeat_sub,
                    !self.busy,
                )
                .clicked()
                {
                    self.start_capture_flow(ctx, CaptureMode::ScrollRepeat);
                }

                ui.add_space(14.0);
                m3_chip(
                    ui,
                    p.success_bg,
                    p.success_fg,
                    &format!("상태: {}", self.status_line),
                );
            });
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    RichText::new("스크롤 · 범위 설정")
                        .size(22.0)
                        .strong()
                        .color(p.on_surface),
                );
                ui.add_space(12.0);

                m3_card(ui, &p, |ui| {
                    ui.label(
                        RichText::new("저장된 캡처 범위 (화면 물리 픽셀)")
                            .size(16.0)
                            .strong()
                            .color(p.on_surface),
                    );
                    ui.label(
                        RichText::new(
                            "드래그로 선택한 영역이 자동 저장되며, [마지막 범위로 스크롤 캡처]에서 사용됩니다.",
                        )
                        .size(12.5)
                        .color(p.on_surface_variant),
                    );
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label("시작 X");
                        ui.add(egui::DragValue::new(&mut self.region.x).range(-8000..=8000));
                        ui.add_space(10.0);

                        ui.label("시작 Y");
                        ui.add(egui::DragValue::new(&mut self.region.y).range(-8000..=8000));
                        ui.add_space(10.0);

                        ui.label("가로 너비(W)");
                        ui.add(egui::DragValue::new(&mut self.region.width).range(20..=8000));
                        ui.add_space(10.0);

                        ui.label("세로 높이(H)");
                        ui.add(egui::DragValue::new(&mut self.region.height).range(20..=8000));
                    });
                });

                ui.add_space(12.0);

                m3_card(ui, &p, |ui| {
                    ui.label(
                        RichText::new("자동 스크롤 동작 설정")
                            .size(16.0)
                            .strong()
                            .color(p.on_surface),
                    );
                    ui.add_space(8.0);

                    egui::Grid::new("scroll_settings_grid")
                        .num_columns(2)
                        .spacing([22.0, 10.0])
                        .show(ui, |ui| {
                            ui.label("1회 스크롤 양 (휠 노치)");
                            ui.add(
                                egui::Slider::new(&mut self.settings.scroll_notches, 1..=12)
                                    .text("노치"),
                            );
                            ui.end_row();

                            ui.label("스크롤 후 대기 시간");
                            ui.add(
                                egui::Slider::new(&mut self.settings.scroll_delay_ms, 100..=1500)
                                    .text("ms"),
                            );
                            ui.end_row();

                            ui.label("최대 프레임 수");
                            ui.add(
                                egui::Slider::new(&mut self.settings.max_frames, 5..=300)
                                    .text("프레임"),
                            );
                            ui.end_row();

                            ui.label("최대 이미지 높이");
                            ui.add(
                                egui::Slider::new(&mut self.settings.max_height, 2000..=60000)
                                    .text("px"),
                            );
                            ui.end_row();
                        });

                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut self.auto_stop_enabled,
                        "페이지 바닥(변화 없음) 감지 시 자동 종료",
                    );
                });
            });
    }

    fn step_doc_capture(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.doc_capture.take() else {
            return;
        };

        let captured = ctx.input(|i| {
            i.events.iter().find_map(|ev| {
                if let egui::Event::Screenshot { image, .. } = ev {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });

        if state.waiting_screenshot {
            if let Some(img) = captured {
                let filename = match state.step {
                    0 => "screenshot_home_light.png",
                    1 => "screenshot_home_dark.png",
                    _ => "screenshot_editor.png",
                };
                save_color_image_png(&img, &state.dir.join(filename));
                state.waiting_screenshot = false;
                state.wait_frames = 4;

                match state.step {
                    0 => {
                        self.theme_mode = ThemeMode::Dark;
                        self.palette = theme::apply_material_theme(ctx, self.theme_mode);
                        state.step = 1;
                    }
                    1 => {
                        self.theme_mode = ThemeMode::Light;
                        self.palette = theme::apply_material_theme(ctx, self.theme_mode);
                        let demo = build_demo_editor_outcome();
                        self.screen = Screen::Editor(CropEditor::from_outcome(ctx, demo));
                        state.step = 2;
                    }
                    _ => {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                        return;
                    }
                }
            }
        } else if state.wait_frames > 0 {
            state.wait_frames -= 1;
        } else {
            state.waiting_screenshot = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
        }

        ctx.request_repaint();
        self.doc_capture = Some(state);
    }
}

fn save_color_image_png(img: &egui::ColorImage, path: &Path) {
    let w = img.width() as u32;
    let h = img.height() as u32;
    let mut raw = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for px in &img.pixels {
        raw.extend_from_slice(&px.to_array());
    }
    if let Some(rgba) = image::RgbaImage::from_raw(w, h, raw) {
        let _ = rgba.save_with_format(path, image::ImageFormat::Png);
    }
}

fn build_demo_editor_outcome() -> CaptureOutcome {
    let (w, h) = (740u32, 360u32);
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([244, 247, 252, 255]));

    // Outer card & blue header bar
    fill_rect(&mut img, 30, 20, 710, 340, [255, 255, 255, 255]);
    fill_rect(&mut img, 30, 20, 710, 72, [26, 115, 232, 255]);
    fill_rect(&mut img, 54, 38, 230, 54, [255, 255, 255, 230]);

    // Simulated content blocks
    fill_rect(&mut img, 54, 92, 300, 110, [55, 65, 81, 255]);
    fill_rect(&mut img, 54, 122, 470, 136, [156, 163, 175, 255]);
    fill_rect(&mut img, 54, 146, 410, 160, [156, 163, 175, 255]);

    // Sensitive info card to demonstrate mosaic
    fill_rect(&mut img, 54, 178, 686, 254, [232, 240, 254, 255]);
    for x in (70..660).step_by(22) {
        fill_rect(&mut img, x, 194, (x + 14).min(670), 238, [26, 115, 232, 255]);
    }
    apply_mosaic(
        &mut img,
        CropRect {
            left: 64,
            top: 188,
            right: 676,
            bottom: 244,
        },
        12,
    );

    // Lower cards
    fill_rect(&mut img, 54, 272, 240, 322, [211, 227, 253, 255]);
    fill_rect(&mut img, 258, 272, 464, 322, [230, 244, 234, 255]);
    fill_rect(&mut img, 482, 272, 686, 322, [254, 243, 199, 255]);

    CaptureOutcome {
        image: img,
        frame_count: 4,
        stopped_reason: StopReason::UserEsc,
    }
}

fn fill_rect(img: &mut image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, rgba: [u8; 4]) {
    let p = image::Rgba(rgba);
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            img.put_pixel(x, y, p);
        }
    }
}

impl eframe::App for ScrollCaptureApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_icon_texture(ctx);
        self.poll_worker(ctx);

        let p = self.palette;

        match &mut self.screen {
            Screen::Home => {
                self.render_sidebar(ctx);
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::central_panel(&ctx.style())
                            .inner_margin(egui::Margin::same(22)),
                    )
                    .show(ctx, |ui| match self.home_tab {
                        HomeTab::Launcher => self.render_launcher(ctx, ui),
                        HomeTab::Settings => self.render_settings(ui),
                    });
            }
            Screen::Editor(editor) => {
                let mut back_to_home = false;
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::central_panel(&ctx.style())
                            .inner_margin(egui::Margin::same(14)),
                    )
                    .show(ctx, |ui| {
                        if let EditorAction::BackToHome = editor.ui(ctx, ui, &p) {
                            back_to_home = true;
                        }
                    });
                if back_to_home {
                    self.screen = Screen::Home;
                    self.home_tab = HomeTab::Launcher;
                }
            }
        }

        self.step_doc_capture(ctx);
    }
}
