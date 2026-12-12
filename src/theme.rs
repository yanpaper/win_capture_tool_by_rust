use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Response, RichText, Shadow, Stroke,
    TextStyle, Vec2,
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
