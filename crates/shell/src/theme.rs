use companion_core::{intent::Page, settings::{Lettering, MenuColours, Settings, Spacing, Theme}};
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
    /// The accent as words on the background.
    pub accent_words: Color32,
    pub accent_soft: Color32,
    pub good: Color32,
    pub warning: Color32,
    pub danger: Color32,
    /// How solid the panels are over the background picture.
    pub panel_strength: f32,
    pub outline: f32,
    pub scale: f32,
    /// How much room is left between things, where 1 is usual.
    pub gap: f32,
    menu: MenuColours,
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
            accent_words: Color32::from_rgb(98, 208, 197),
            accent_soft: Color32::from_rgb(91, 127, 168),
            good: Color32::from_rgb(24, 92, 58),
            warning: Color32::from_rgb(244, 187, 78),
            danger: Color32::from_rgb(146, 24, 28),
            panel_strength: 0.86,
            outline: 0.0,
            scale: settings.text_scale,
            gap: match settings.spacing {
                Spacing::Close => 0.65,
                Spacing::Normal => 1.0,
                Spacing::Roomy => 1.5,
            },
            menu: settings.menu,
        };
        match settings.theme {
            Theme::Evening => normal,
            Theme::Daylight => Self {
                background: Color32::from_rgb(244, 239, 229),
                navigation: Color32::from_rgb(252, 249, 243),
                surface: Color32::WHITE,
                on_dark: Color32::from_rgb(20, 29, 43),
                on_dark_soft: Color32::from_rgb(44, 54, 68),
                accent_words: Color32::from_rgb(6, 78, 74),
                accent_soft: Color32::from_rgb(70, 96, 122),
                warning: Color32::from_rgb(176, 84, 0),
                ..normal
            },
            Theme::Strong => Self {
                background: Color32::BLACK,
                navigation: Color32::BLACK,
                surface: Color32::WHITE,
                ink: Color32::BLACK,
                ink_soft: Color32::BLACK,
                on_dark: Color32::WHITE,
                on_dark_soft: Color32::WHITE,
                accent: Color32::from_rgb(120, 240, 225),
                accent_words: Color32::from_rgb(120, 240, 225),
                accent_soft: Color32::WHITE,
                panel_strength: 1.0,
                outline: 2.0,
                menu: MenuColours::Plain,
                ..normal
            },
        }
    }

    /// The colour of one item in the list on the left. Each was checked to keep
    /// dark words at 7 to 1 or better, and to differ from its neighbours with
    /// red, green and blue colour blindness.
    pub fn menu_colour(&self, page: Page) -> Option<Color32> {
        let index = match page {
            Page::Home | Page::Weather | Page::News | Page::Calendar | Page::People | Page::Hobbies | Page::Player | Page::Games => 0,
            Page::Internet => 1,
            Page::Money => 2,
            Page::Documents | Page::Spreadsheets | Page::Presentations => 3,
            Page::Photos => 4,
            Page::Email => 5,
            Page::Files => 6,
            Page::Help | Page::Scam => 7,
            Page::Settings => 8,
        };
        const PASTEL: [[u8; 3]; 9] = [
            [255, 214, 165], [168, 218, 240], [190, 230, 190], [203, 196, 245], [255, 240, 170],
            [150, 225, 215], [238, 214, 190], [248, 196, 222], [184, 198, 214],
        ];
        const BLUE_AND_YELLOW: [[u8; 3]; 9] = [
            [255, 226, 130], [160, 200, 245], [255, 240, 190], [120, 175, 235], [255, 214, 90],
            [195, 220, 250], [255, 232, 160], [140, 190, 240], [222, 232, 245],
        ];
        let [r, g, b] = match self.menu {
            MenuColours::Pastel => PASTEL[index],
            MenuColours::ColourBlind => BLUE_AND_YELLOW[index],
            MenuColours::Plain => return None,
        };
        Some(Color32::from_rgb(r, g, b))
    }

    pub fn text(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Proportional)
    }

    pub fn bold(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Name("bold".into()))
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let look = *self;
        let light = look.background.intensity() > 0.5;
        ctx.set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = vec2(14.0, 12.0) * look.gap;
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

/// The files of one kind of letters, ordinary and bold, and how much smaller
/// they are drawn to look the same size as the others.
pub fn letters(lettering: Lettering) -> (&'static [u8], &'static [u8], f32) {
    // The dyslexia letters are drawn much larger than the others at the same size.
    match lettering {
        Lettering::Clear => (
            include_bytes!("../../../assets/AtkinsonHyperlegible-Regular.ttf"),
            include_bytes!("../../../assets/AtkinsonHyperlegible-Bold.ttf"),
            1.0,
        ),
        Lettering::Familiar => (
            include_bytes!("../../../assets/LiberationSans-Regular.ttf"),
            include_bytes!("../../../assets/LiberationSans-Bold.ttf"),
            0.97,
        ),
        Lettering::Dyslexia => (
            include_bytes!("../../../assets/OpenDyslexic-Regular.otf"),
            include_bytes!("../../../assets/OpenDyslexic-Bold.otf"),
            0.8,
        ),
    }
}

pub fn install_fonts(ctx: &egui::Context, lettering: Lettering) {
    let mut fonts = FontDefinitions::default();
    let (regular, bold, scale) = letters(lettering);
    for (name, data) in [("regular", regular), ("bold", bold)] {
        let tweak = egui::FontTweak { scale, ..Default::default() };
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data).tweak(tweak)));
    }
    let mut fallbacks = fonts.families[&FontFamily::Proportional].clone();
    fallbacks.insert(0, "regular".into());
    let mut bold = fallbacks.clone();
    bold[0] = "bold".into();
    fonts.families.insert(FontFamily::Proportional, fallbacks);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
}
