#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod clipboard;
mod editor;
mod hud;
mod overlay;
mod stitch;
mod theme;
mod types;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, IconData};

pub const APP_WINDOW_TITLE: &str = "Win Capture Tool";

fn load_korean_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\malgun.ttf",
        r"C:\Windows\Fonts\malgunbd.ttf",
        r"C:\Windows\Fonts\gulim.ttc",
    ];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ko_font".to_owned(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "ko_font".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("ko_font".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

fn load_embedded_window_icon() -> Option<Arc<IconData>> {
    let png_bytes = include_bytes!("../assets/app_icon.png");
    let img = image::load_from_memory(png_bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn parse_doc_capture_arg() -> Option<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--capture-docs" {
            if let Some(dir) = args.next() {
                return Some(PathBuf::from(dir));
            }
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    capture::enable_dpi_awareness();
    let doc_dir = parse_doc_capture_arg();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_WINDOW_TITLE)
        .with_inner_size([980.0, 740.0])
        .with_min_inner_size([740.0, 580.0]);

    if let Some(icon) = load_embedded_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Win Capture Tool",
        options,
        Box::new(|cc| {
            load_korean_fonts(&cc.egui_ctx);
            theme::apply_material_theme(&cc.egui_ctx, theme::ThemeMode::Light);
            Ok(Box::new(app::ScrollCaptureApp::new_with_doc_capture(doc_dir)))
        }),
    )
}
