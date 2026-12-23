use companion_core::settings::Settings;
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, vec2};
use std::sync::Arc;

/// Colours and sizes for the current settings. Every text and background pair
/// used together has a contrast of at least 7 to 1 for body text.
#[derive(Clone, Copy)]
pub struct Look {
    pub background: Color32,
    pub navigation: Color32,
    pub surface: Color32,
    pub ink: Color32,
    pub ink_soft: Color32,
    pub on_dark: Color32,
    pub on_dark_soft: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub good: Color32,
    pub warning: Color32,
    pub danger: Color32,
    /// How solid the panels are over the background picture.
    pub panel_strength: f32,
    pub outline: f32,
    pub scale: f32,
}

impl Look {
    pub fn new(settings: &Settings) -> Self {
        let normal = Self {
            background: Color32::from_rgb(11, 23, 48),
            navigation: Color32::from_rgb(17, 33, 65),
            surface: Color32::from_rgb(250, 246, 238),
            ink: Color32::from_rgb(20, 29, 43),
            ink_soft: Color32::from_rgb(62, 73, 89),
            on_dark: Color32::from_rgb(250, 248, 243),
            on_dark_soft: Color32::from_rgb(200, 212, 230),
            accent: Color32::from_rgb(98, 208, 197),
            accent_soft: Color32::from_rgb(91, 127, 168),
            good: Color32::from_rgb(24, 92, 58),
            warning: Color32::from_rgb(244, 187, 78),
            danger: Color32::from_rgb(146, 24, 28),
            panel_strength: 0.86,
            outline: 0.0,
            scale: settings.text_scale,
        };
        if !settings.high_contrast {
            return normal;
        }
        Self {
            background: Color32::BLACK,
            navigation: Color32::BLACK,
            surface: Color32::WHITE,
            ink: Color32::BLACK,
            ink_soft: Color32::BLACK,
            on_dark: Color32::WHITE,
            on_dark_soft: Color32::WHITE,
            accent: Color32::from_rgb(120, 240, 225),
            accent_soft: Color32::WHITE,
            panel_strength: 1.0,
            outline: 2.0,
            ..normal
        }
    }

    pub fn text(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Proportional)
    }

    pub fn bold(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Name("bold".into()))
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let look = *self;
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = vec2(14.0, 12.0);
            style.spacing.scroll.bar_width = 16.0;
            style.spacing.scroll.floating = false;
            style.text_styles.iter_mut().for_each(|(_, font)| *font = look.text(20.0));
            style.visuals.panel_fill = look.background;
            style.visuals.window_fill = look.surface;
            style.visuals.override_text_color = None;
            style.visuals.selection.bg_fill = Color32::from_rgb(160, 215, 208);
            style.visuals.selection.stroke = Stroke::new(3.0, look.ink);
            style.visuals.text_cursor.stroke = Stroke::new(3.0, look.ink);
            style.visuals.text_edit_bg_color = Some(Color32::WHITE);
        });
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = include_bytes!("../../../assets/AtkinsonHyperlegible-Regular.ttf");
    let bold = include_bytes!("../../../assets/AtkinsonHyperlegible-Bold.ttf");
    fonts.font_data.insert("regular".into(), Arc::new(FontData::from_static(regular)));
    fonts.font_data.insert("bold".into(), Arc::new(FontData::from_static(bold)));
    let mut fallbacks = fonts.families[&FontFamily::Proportional].clone();
    fallbacks.insert(0, "regular".into());
    let mut bold = fallbacks.clone();
    bold[0] = "bold".into();
    fonts.families.insert(FontFamily::Proportional, fallbacks);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
}
