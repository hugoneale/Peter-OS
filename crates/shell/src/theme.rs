use companion_core::{intent::Page, settings::{Lettering, MenuColours, Settings, Spacing, Theme}};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, vec2};
use std::sync::Arc;

/// Colours and sizes for the current settings. Every text and background pair
/// used together has a contrast of at least 7 to 1.
#[derive(Clone, Copy)]
pub struct Look {
    /// Behind everything.
    pub background: Color32,
    /// Buttons that are not the main one, and the bar at the bottom.
    pub navigation: Color32,
    pub surface: Color32,
    /// A quieter part of a panel.
    pub ink: Color32,
    pub ink_soft: Color32,
    /// Words on the background and on ordinary buttons.
    pub on_dark: Color32,
    pub on_dark_soft: Color32,
    /// The main button, and whatever is chosen.
    pub accent: Color32,
    pub on_accent: Color32,
    /// The accent as words and pictures.
    pub accent_words: Color32,
    /// The accent as a quiet fill, with ordinary words on it.
    pub accent_faint: Color32,
    /// The edges of things that can be pressed.
    pub accent_soft: Color32,
    /// The edges of things that can't.
    pub line: Color32,
    pub good: Color32,
    /// The ring around whatever the keyboard is on.
    pub warning: Color32,
    /// News that should not be missed.
    pub alert: Color32,
    pub on_alert: Color32,
    /// Always with white words on it.
    pub danger: Color32,
    pub danger_words: Color32,
    pub danger_faint: Color32,
    /// The list on the left.
    pub rail: Color32,
    pub on_rail: Color32,
    pub rail_line: Color32,
    /// The place in the list that is open.
    pub here: Color32,
    pub on_here: Color32,
    /// How wide the edges of panels are.
    pub outline: f32,
    pub scale: f32,
    /// How much room is left between things, where 1 is usual.
    pub gap: f32,
    /// Drawn as paper and cloth, by `finish`.
    pub paper: bool,
    menu: MenuColours,
}

const fn rgb(colour: u32) -> Color32 {
    Color32::from_rgb((colour >> 16) as u8, (colour >> 8) as u8, colour as u8)
}

impl Look {
    pub fn new(settings: &Settings) -> Self {
        let day = Self {
            background: rgb(0xeef0ee),
            navigation: Color32::WHITE,
            surface: Color32::WHITE,
            ink: rgb(0x131f2e),
            ink_soft: rgb(0x3b4858),
            on_dark: rgb(0x131f2e),
            on_dark_soft: rgb(0x3b4858),
            accent: rgb(0x0a4f4c),
            on_accent: Color32::WHITE,
            accent_words: rgb(0x0a4f4c),
            accent_faint: rgb(0xdcefec),
            accent_soft: rgb(0x6b7886),
            line: rgb(0xc3cbd1),
            good: rgb(0x17543a),
            warning: rgb(0xd97800),
            alert: rgb(0xffe08a),
            on_alert: rgb(0x131f2e),
            danger: rgb(0x8c1519),
            danger_words: rgb(0x8c1519),
            danger_faint: rgb(0xfbe6e4),
            rail: rgb(0x10233c),
            on_rail: Color32::WHITE,
            rail_line: rgb(0x33496a),
            here: Color32::WHITE,
            on_here: rgb(0x10233c),
            outline: 1.0,
            scale: settings.text_scale,
            gap: match settings.spacing {
                Spacing::Close => 0.65,
                Spacing::Normal => 1.0,
                Spacing::Roomy => 1.5,
            },
            paper: false,
            menu: settings.menu,
        };
        match settings.theme {
            Theme::Daylight => day,
            Theme::Paper => Self {
                background: rgb(0xeadfc6),
                navigation: rgb(0xf9f3e3),
                surface: rgb(0xfbf6e9),
                ink: rgb(0x231c14),
                ink_soft: rgb(0x453a2c),
                on_dark: rgb(0x231c14),
                on_dark_soft: rgb(0x3f3527),
                accent: rgb(0x1d4a38),
                on_accent: rgb(0xfdf8ea),
                accent_words: rgb(0x1a4433),
                accent_faint: rgb(0xe2e6cf),
                accent_soft: rgb(0x7b6a4f),
                line: rgb(0xb9a888),
                good: rgb(0x174222),
                warning: rgb(0xb85400),
                alert: rgb(0xf0cf7a),
                on_alert: rgb(0x231c14),
                danger: rgb(0x741717),
                danger_words: rgb(0x741717),
                danger_faint: rgb(0xf5dfd2),
                rail: rgb(0x1f4334),
                on_rail: rgb(0xfdf8ea),
                rail_line: rgb(0xb79a5b),
                here: rgb(0xfbf6e9),
                on_here: rgb(0x231c14),
                paper: true,
                ..day
            },
            Theme::Evening => Self {
                background: rgb(0x0d1828),
                navigation: rgb(0x17273c),
                surface: rgb(0x17273c),
                ink: rgb(0xf8fafc),
                ink_soft: rgb(0xcbd6e3),
                on_dark: rgb(0xf8fafc),
                on_dark_soft: rgb(0xcbd6e3),
                accent: rgb(0x7adccf),
                on_accent: rgb(0x08231f),
                accent_words: rgb(0x7adccf),
                accent_faint: rgb(0x173f47),
                accent_soft: rgb(0x8397b0),
                line: rgb(0x354963),
                good: rgb(0xa5e3bb),
                warning: rgb(0xffc24b),
                danger_words: rgb(0xffc4bf),
                danger_faint: rgb(0x4d2229),
                rail: rgb(0x0a1321),
                rail_line: rgb(0x2a3c55),
                here: rgb(0xdff5f1),
                ..day
            },
            Theme::Strong => Self {
                background: Color32::BLACK,
                navigation: Color32::BLACK,
                surface: Color32::BLACK,
                ink: Color32::WHITE,
                ink_soft: Color32::WHITE,
                on_dark: Color32::WHITE,
                on_dark_soft: Color32::WHITE,
                accent: rgb(0xffe100),
                on_accent: Color32::BLACK,
                accent_words: rgb(0xffe100),
                accent_faint: Color32::BLACK,
                accent_soft: Color32::WHITE,
                line: Color32::WHITE,
                good: Color32::WHITE,
                warning: rgb(0x00e5ff),
                alert: Color32::WHITE,
                on_alert: Color32::BLACK,
                danger_words: Color32::WHITE,
                danger_faint: Color32::BLACK,
                rail: Color32::BLACK,
                rail_line: Color32::WHITE,
                here: rgb(0xffe100),
                on_here: Color32::BLACK,
                outline: 2.0,
                menu: MenuColours::Plain,
                ..day
            },
        }
    }

    /// Fill and words for something that may be chosen.
    pub fn accent_if(&self, on: bool) -> (Color32, Color32) {
        if on { (self.accent, self.on_accent) } else { (self.surface, self.ink) }
    }

    /// Around a panel.
    pub fn edge(&self) -> Stroke {
        Stroke::new(self.outline, self.line)
    }

    /// Around something that can be pressed.
    pub fn press_edge(&self) -> Stroke {
        Stroke::new(self.outline.max(1.5), self.accent_soft)
    }

    /// The colour of one item in the list on the left. Each was checked to keep
    /// dark words at 7 to 1 or better, and to differ from its neighbours with
    /// red, green and blue colour blindness.
    pub fn menu_colour(&self, page: Page) -> Option<Color32> {
        let index = match page {
            Page::Home | Page::Weather | Page::News | Page::Calendar | Page::Hobbies | Page::Player | Page::Games => 0,
            Page::Internet => 1,
            Page::Money => 2,
            Page::Documents | Page::Spreadsheets | Page::Presentations => 3,
            Page::Photos => 4,
            Page::Email => 5,
            Page::Files => 6,
            Page::Help | Page::Scam => 7,
            Page::Settings => 8,
            Page::People => 9,
            Page::Map => 10,
            Page::Watch => 11,
        };
        const PASTEL: [[u8; 3]; 12] = [
            [255, 214, 165], [168, 218, 240], [190, 230, 190], [203, 196, 245], [255, 240, 170],
            [150, 225, 215], [238, 214, 190], [248, 196, 222], [184, 198, 214], [255, 200, 180],
            [208, 226, 170], [214, 190, 236],
        ];
        const BLUE_AND_YELLOW: [[u8; 3]; 12] = [
            [255, 226, 130], [160, 200, 245], [255, 240, 190], [120, 175, 235], [255, 214, 90],
            [195, 220, 250], [255, 232, 160], [140, 190, 240], [222, 232, 245], [130, 180, 235],
            [240, 236, 200], [170, 205, 240],
        ];
        const PRINTED: [[u8; 3]; 12] = [
            [232, 190, 120], [168, 200, 208], [178, 202, 150], [200, 190, 214], [238, 216, 140],
            [150, 200, 184], [222, 196, 164], [230, 178, 170], [196, 196, 184], [236, 188, 156],
            [204, 206, 140], [206, 184, 206],
        ];
        let [r, g, b] = match self.menu {
            MenuColours::Pastel if self.paper => PRINTED[index],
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

    /// For the names of pages and pop-ups.
    pub fn title(&self, size: f32) -> FontId {
        FontId::new(size * self.scale, FontFamily::Name("title".into()))
    }

    /// A colour, and what it becomes with the mouse on it and when it is pressed.
    pub fn shades(fill: Color32) -> [Color32; 3] {
        let towards = if fill.intensity() > 0.5 { Color32::BLACK } else { Color32::WHITE };
        [fill, fill.lerp_to_gamma(towards, 0.09), fill.lerp_to_gamma(towards, 0.2)]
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
            if look.paper {
                // The bar for moving up and down: a brown handle in a paler groove.
                style.visuals.extreme_bg_color = rgb(0xd3c4a2);
                let held = &mut style.visuals.widgets;
                for (part, colour) in [(&mut held.inactive, 0x6b5a40), (&mut held.hovered, 0x4f412c), (&mut held.active, 0x231c14)] {
                    part.bg_fill = rgb(colour);
                    part.fg_stroke.color = rgb(colour);
                }
            }
            style.visuals.window_fill = look.surface;
            style.visuals.override_text_color = None;
            style.visuals.selection.bg_fill = if light { rgb(0xa0d7d0) } else { rgb(0x2b6f7a) };
            style.visuals.selection.stroke = Stroke::new(3.0, look.ink);
            style.visuals.text_cursor.stroke = Stroke::new(3.0, look.ink);
            style.visuals.text_edit_bg_color = Some(look.surface);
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

pub fn install_fonts(ctx: &egui::Context, lettering: Lettering, theme: Theme) {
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
    let mut title = bold.clone();
    // Someone who has chosen other letters gets them in the titles as well.
    if theme == Theme::Paper && lettering == Lettering::Clear {
        let printed = FontData::from_static(include_bytes!("../../../assets/LibreBaskerville-Bold.ttf"));
        fonts.font_data.insert("title".into(), Arc::new(printed.tweak(egui::FontTweak { scale: 0.82, ..Default::default() })));
        title.insert(0, "title".into());
    }
    fonts.families.insert(FontFamily::Name("title".into()), title);
    fonts.families.insert(FontFamily::Proportional, fallbacks);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
}
