use egui::{Color32, CornerRadius, Stroke, Style, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

/// Color tokens mirrored verbatim from root DESIGN.md (Moss Console).
#[derive(Debug, Clone, Copy)]
pub struct MossTokens {
    pub canvas: Color32,
    pub surface: Color32,
    pub rail: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub divider: Color32,
    pub control_border: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_fg: Color32,
    pub accent_text: Color32,
    pub focus: Color32,
    pub error: Color32,
    pub error_tint: Color32,
    pub error_on_tint: Color32,
    pub warning: Color32,
    pub warning_tint: Color32,
    pub warning_on_tint: Color32,
    pub ok: Color32,
    pub ok_tint: Color32,
    pub ok_on_tint: Color32,
    pub disabled_bg: Color32,
    pub disabled_fg: Color32,
}

impl MossTokens {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    pub const fn light() -> Self {
        Self {
            canvas: Color32::from_rgb(0xF2, 0xF4, 0xF0),
            surface: Color32::from_rgb(0xFC, 0xFD, 0xFA),
            rail: Color32::from_rgb(0xE7, 0xEB, 0xE3),
            hover: Color32::from_rgb(0xEC, 0xEF, 0xE8),
            selected: Color32::from_rgb(0xE0, 0xEC, 0xE4),
            divider: Color32::from_rgb(0xCD, 0xD4, 0xC8),
            control_border: Color32::from_rgb(0x71, 0x7D, 0x73),
            ink: Color32::from_rgb(0x1A, 0x22, 0x1C),
            muted: Color32::from_rgb(0x4A, 0x56, 0x4D),
            accent: Color32::from_rgb(0x24, 0x5E, 0x3E),
            accent_hover: Color32::from_rgb(0x1B, 0x48, 0x2F),
            accent_fg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent_text: Color32::from_rgb(0x1E, 0x52, 0x35),
            focus: Color32::from_rgb(0x24, 0x5E, 0x3E),
            error: Color32::from_rgb(0xA3, 0x26, 0x1F),
            error_tint: Color32::from_rgb(0xF9, 0xEA, 0xE8),
            error_on_tint: Color32::from_rgb(0x8F, 0x1F, 0x18),
            warning: Color32::from_rgb(0x85, 0x50, 0x00),
            warning_tint: Color32::from_rgb(0xF7, 0xF0, 0xDF),
            warning_on_tint: Color32::from_rgb(0x6E, 0x41, 0x00),
            ok: Color32::from_rgb(0x1B, 0x61, 0x36),
            ok_tint: Color32::from_rgb(0xE3, 0xF1, 0xE7),
            ok_on_tint: Color32::from_rgb(0x17, 0x52, 0x2E),
            disabled_bg: Color32::from_rgb(0xE4, 0xE8, 0xE0),
            disabled_fg: Color32::from_rgb(0x59, 0x63, 0x5B),
        }
    }

    pub const fn dark() -> Self {
        Self {
            canvas: Color32::from_rgb(0x12, 0x17, 0x14),
            surface: Color32::from_rgb(0x1A, 0x21, 0x1C),
            rail: Color32::from_rgb(0x0E, 0x12, 0x0F),
            hover: Color32::from_rgb(0x23, 0x2C, 0x26),
            selected: Color32::from_rgb(0x1B, 0x33, 0x25),
            divider: Color32::from_rgb(0x31, 0x3D, 0x35),
            control_border: Color32::from_rgb(0x6C, 0x78, 0x6E),
            ink: Color32::from_rgb(0xE8, 0xEC, 0xE8),
            muted: Color32::from_rgb(0xA3, 0xAE, 0xA5),
            accent: Color32::from_rgb(0x70, 0xC8, 0x96),
            accent_hover: Color32::from_rgb(0x8E, 0xD5, 0xAD),
            accent_fg: Color32::from_rgb(0x07, 0x1F, 0x12),
            accent_text: Color32::from_rgb(0x80, 0xD4, 0xA4),
            focus: Color32::from_rgb(0x70, 0xC8, 0x96),
            error: Color32::from_rgb(0xF4, 0x8F, 0x86),
            error_tint: Color32::from_rgb(0x34, 0x1C, 0x1B),
            error_on_tint: Color32::from_rgb(0xF7, 0xA1, 0x99),
            warning: Color32::from_rgb(0xF0, 0xBC, 0x63),
            warning_tint: Color32::from_rgb(0x30, 0x26, 0x15),
            warning_on_tint: Color32::from_rgb(0xF4, 0xCA, 0x7D),
            ok: Color32::from_rgb(0x76, 0xCF, 0xA0),
            ok_tint: Color32::from_rgb(0x17, 0x2E, 0x21),
            ok_on_tint: Color32::from_rgb(0x8A, 0xD9, 0xAF),
            disabled_bg: Color32::from_rgb(0x22, 0x2A, 0x24),
            disabled_fg: Color32::from_rgb(0x8C, 0x98, 0x8E),
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    let mut style = Style {
        visuals: build_visuals(mode),
        ..(*ctx.global_style()).clone()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    match mode {
        ThemeMode::Light => {
            ctx.set_style_of(egui::Theme::Light, style);
            ctx.set_theme(egui::ThemePreference::Light);
        }
        ThemeMode::Dark => {
            ctx.set_style_of(egui::Theme::Dark, style);
            ctx.set_theme(egui::ThemePreference::Dark);
        }
    }
}

fn build_visuals(mode: ThemeMode) -> Visuals {
    let t = MossTokens::for_mode(mode);
    let mut visuals = match mode {
        ThemeMode::Light => Visuals::light(),
        ThemeMode::Dark => Visuals::dark(),
    };
    visuals.panel_fill = t.canvas;
    visuals.window_fill = t.surface;
    visuals.faint_bg_color = t.rail;
    visuals.extreme_bg_color = t.surface;
    visuals.override_text_color = Some(t.ink);
    visuals.selection.bg_fill = t.selected;
    visuals.selection.stroke = Stroke::new(1.5, t.focus);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0, t.control_border);

    let ctrl_radius = CornerRadius::same(4);
    visuals.widgets.noninteractive.bg_fill = t.surface;
    visuals.widgets.noninteractive.weak_bg_fill = t.surface;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.ink);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.divider);
    visuals.widgets.noninteractive.corner_radius = ctrl_radius;

    visuals.widgets.inactive.bg_fill = t.surface;
    visuals.widgets.inactive.weak_bg_fill = t.surface;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, t.ink);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, t.control_border);
    visuals.widgets.inactive.corner_radius = ctrl_radius;

    visuals.widgets.hovered.bg_fill = t.hover;
    visuals.widgets.hovered.weak_bg_fill = t.hover;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, t.ink);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.5, t.focus);
    visuals.widgets.hovered.corner_radius = ctrl_radius;

    visuals.widgets.active.bg_fill = t.selected;
    visuals.widgets.active.weak_bg_fill = t.selected;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, t.ink);
    visuals.widgets.active.bg_stroke = Stroke::new(2.0, t.focus);
    visuals.widgets.active.corner_radius = ctrl_radius;
    visuals
}
