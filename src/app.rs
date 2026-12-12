use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use eframe::egui::{
    self, ColorImage, RichText, TextureHandle, TextureOptions, Vec2, ViewportCommand,
};

use crate::capture;
use crate::editor::{CropEditor, EditorAction};
use crate::hud::CaptureHud;
use crate::overlay;
use crate::theme::{
    self, m3_card, m3_chip, m3_filled_button, m3_outlined_button, m3_tonal_button,
    MaterialPalette, ThemeMode,
};
use crate::types::{CaptureOutcome, CaptureRect, CaptureSettings};

enum Screen {
    Home,
    Editor(CropEditor),
}

enum WorkerEvent {
    RegionSelected(CaptureRect),
    Cancelled,
    Completed(CaptureOutcome),
}

pub struct ScrollCaptureApp {
    screen: Screen,
    region: CaptureRect,
    settings: CaptureSettings,
    auto_stop_enabled: bool,
    busy: bool,
    status_line: String,
    worker_rx: Option<Receiver<WorkerEvent>>,
    theme_mode: ThemeMode,
    palette: MaterialPalette,
    app_icon_tex: Option<TextureHandle>,
}

impl Default for ScrollCaptureApp {
    fn default() -> Self {
        let mode = ThemeMode::Light;
        Self {
            screen: Screen::Home,
            region: CaptureRect::default(),
            settings: CaptureSettings::default(),
            auto_stop_enabled: true,
            busy: false,
            status_line: "캡처할 영역을 지정한 뒤 시작 버튼을 눌러주세요.".to_string(),
            worker_rx: None,
            theme_mode: mode,
            palette: MaterialPalette::for_mode(mode),
            app_icon_tex: None,
        }
    }
}

impl ScrollCaptureApp {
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

    fn start_capture_flow(&mut self, ctx: &egui::Context, ask_region: bool) {
        if self.busy {
            return;
        }
        if !ask_region && !self.region.is_valid() {
            self.status_line = "캡처 영역의 가로·세로는 최소 20px 이상이어야 합니다.".to_string();
            return;
        }

        self.busy = true;
        self.status_line = if ask_region {
            "영역 선택 오버레이를 여는 중...".to_string()
        } else {
            "지정된 범위로 스크롤 캡처를 시작합니다...".to_string()
        };

        let mut settings = self.settings;
        if !self.auto_stop_enabled {
            settings.auto_stop_same_frames = 0;
        }
        let preset_region = self.region;
        let ctx_clone = ctx.clone();
        let main_hwnd = capture::find_app_window(crate::APP_WINDOW_TITLE);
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

            let chosen = if ask_region {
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

            let _ = tx.send(WorkerEvent::Completed(outcome));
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
                self.status_line = "영역 선택이 취소되었습니다.".to_string();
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

    fn render_top_app_bar(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = self.palette;
        m3_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                if let Some(tex) = &self.app_icon_tex {
                    ui.image((tex.id(), Vec2::splat(36.0)));
                    ui.add_space(4.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Win Scroll Capture")
                            .size(20.0)
                            .strong()
                            .color(p.on_surface),
                    );
                    ui.label(
                        RichText::new("어떤 창에서든 스크롤 캡처 · ESC 즉시 종료 · 캡처 후 크롭")
                            .size(12.5)
                            .color(p.on_surface_variant),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if m3_outlined_button(ui, &p, self.theme_mode.label_ko()).clicked() {
                        self.theme_mode = self.theme_mode.toggle();
                        self.palette = theme::apply_material_theme(ctx, self.theme_mode);
                    }
                });
            });
        });
    }
}

impl eframe::App for ScrollCaptureApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_icon_texture(ctx);
        self.poll_worker(ctx);

        let p = self.palette;

        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                self.render_top_app_bar(ctx, ui);
                ui.add_space(12.0);

                match &mut self.screen {
                    Screen::Home => {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // Primary action card
                                m3_card(ui, &p, |ui| {
                                    ui.label(
                                        RichText::new("캡처 시작")
                                            .size(16.0)
                                            .strong()
                                            .color(p.on_surface),
                                    );
                                    ui.add_space(6.0);

                                    ui.horizontal_wrapped(|ui| {
                                        if m3_filled_button(
                                            ui,
                                            &p,
                                            "영역 선택 후 스크롤 캡처 시작",
                                            Vec2::new(250.0, 44.0),
                                            !self.busy,
                                        )
                                        .clicked()
                                        {
                                            self.start_capture_flow(ctx, true);
                                        }

                                        if m3_tonal_button(
                                            ui,
                                            &p,
                                            "지정된 범위로 바로 캡처",
                                            Vec2::new(205.0, 44.0),
                                            !self.busy,
                                        )
                                        .clicked()
                                        {
                                            self.start_capture_flow(ctx, false);
                                        }
                                    });

                                    ui.add_space(8.0);
                                    m3_chip(
                                        ui,
                                        p.info_bg,
                                        p.info_fg,
                                        "팁: 스크롤 캡처 중 언제든지 ESC 키를 누르면 즉시 멈추고 크롭 편집기가 열립니다.",
                                    );
                                });

                                ui.add_space(12.0);

                                // Capture range card (horizontal width & coordinates)
                                m3_card(ui, &p, |ui| {
                                    ui.label(
                                        RichText::new("캡처 범위 (화면 물리 픽셀)")
                                            .size(16.0)
                                            .strong()
                                            .color(p.on_surface),
                                    );
                                    ui.label(
                                        RichText::new(
                                            "드래그로 선택한 범위가 저장되며, 가로 너비(W)와 좌표를 직접 조정해 반복 캡처할 수 있습니다.",
                                        )
                                        .size(12.5)
                                        .color(p.on_surface_variant),
                                    );
                                    ui.add_space(8.0);

                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("시작 X");
                                        ui.add(
                                            egui::DragValue::new(&mut self.region.x)
                                                .range(-8000..=8000),
                                        );
                                        ui.add_space(10.0);

                                        ui.label("시작 Y");
                                        ui.add(
                                            egui::DragValue::new(&mut self.region.y)
                                                .range(-8000..=8000),
                                        );
                                        ui.add_space(10.0);

                                        ui.label("가로 너비(W)");
                                        ui.add(
                                            egui::DragValue::new(&mut self.region.width)
                                                .range(20..=8000),
                                        );
                                        ui.add_space(10.0);

                                        ui.label("세로 높이(H)");
                                        ui.add(
                                            egui::DragValue::new(&mut self.region.height)
                                                .range(20..=8000),
                                        );
                                    });
                                });

                                ui.add_space(12.0);

                                // Scroll settings card
                                m3_card(ui, &p, |ui| {
                                    ui.label(
                                        RichText::new("스크롤 동작 설정")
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
                                                egui::Slider::new(
                                                    &mut self.settings.scroll_notches,
                                                    1..=12,
                                                )
                                                .text("노치"),
                                            );
                                            ui.end_row();

                                            ui.label("스크롤 후 대기 시간");
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.settings.scroll_delay_ms,
                                                    100..=1500,
                                                )
                                                .text("ms"),
                                            );
                                            ui.end_row();

                                            ui.label("최대 프레임 수");
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.settings.max_frames,
                                                    5..=300,
                                                )
                                                .text("프레임"),
                                            );
                                            ui.end_row();

                                            ui.label("최대 이미지 높이");
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.settings.max_height,
                                                    2000..=60000,
                                                )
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

                                ui.add_space(12.0);

                                // Usage guide & status card
                                m3_card(ui, &p, |ui| {
                                    ui.label(
                                        RichText::new("사용 안내")
                                            .size(16.0)
                                            .strong()
                                            .color(p.on_surface),
                                    );
                                    ui.add_space(4.0);
                                    ui.label("1. 캡처할 창(브라우저, PDF, 메신저, 탐색기 등)을 화면에 띄워둡니다.");
                                    ui.label("2. [영역 선택 후 스크롤 캡처 시작]을 눌러 마우스 드래그로 가로·세로 범위를 지정합니다.");
                                    ui.label("3. 원하는 위치까지 스크롤되면 ESC 키를 눌러 즉시 종료합니다.");
                                    ui.label("4. 크롭 편집기에서 8방향 핸들로 자른 뒤 클립보드 복사 또는 PNG/JPG로 저장합니다.");
                                    ui.add_space(8.0);
                                    m3_chip(
                                        ui,
                                        p.success_bg,
                                        p.success_fg,
                                        &format!("상태: {}", self.status_line),
                                    );
                                });
                            });
                    }
                    Screen::Editor(editor) => {
                        if let EditorAction::BackToHome = editor.ui(ctx, ui, &p) {
                            self.screen = Screen::Home;
                        }
                    }
                }
            });
    }
}
