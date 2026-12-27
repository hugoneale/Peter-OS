//! Colours that a file only gives a name for, and that its theme decides.

use crate::{
    canvas::{BLACK, Colour, WHITE},
    docx::colour,
    xml::Element,
};
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct Theme {
    colours: HashMap<String, Colour>,
    /// Other names for some of them, which slides may choose for themselves.
    names: HashMap<String, String>,
    pub headings: Option<String>,
    pub words: Option<String>,
}

const ORDER: [&str; 12] = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
const USUAL: [Colour; 12] = [WHITE, BLACK, [231, 230, 230], [68, 84, 106], [68, 114, 196], [237, 125, 49], [165, 165, 165], [255, 192, 0], [91, 155, 213], [112, 173, 71], [5, 99, 193], [149, 79, 114]];

/// The first colours that old files count.
const COUNTED: [u32; 56] = [
    0x000000, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xc0c0c0, 0x808080, 0x9999ff, 0x993366, 0xffffcc, 0xccffff, 0x660066, 0xff8080, 0x0066cc, 0xccccff, 0x000080, 0xff00ff, 0xffff00, 0x00ffff,
    0x800080, 0x800000, 0x008080, 0x0000ff, 0x00ccff, 0xccffff, 0xccffcc, 0xffff99, 0x99ccff, 0xff99cc, 0xcc99ff, 0xffcc99, 0x3366ff, 0x33cccc, 0x99cc00, 0xffcc00, 0xff9900, 0xff6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];

pub fn counted(index: usize) -> Option<Colour> {
    let index = if index < 8 { index } else { index - 8 };
    COUNTED.get(index).map(|colour| [(colour >> 16) as u8, (colour >> 8) as u8, *colour as u8])
}

fn to_hsl([r, g, b]: Colour) -> [f64; 3] {
    let [r, g, b] = [r, g, b].map(|part| f64::from(part) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let light = f64::midpoint(most, least);
    let apart = most - least;
    if apart < 1e-9 {
        return [0.0, 0.0, light];
    }
    let strong = apart / (1.0 - (2.0 * light - 1.0).abs());
    let turn = if most == r { ((g - b) / apart).rem_euclid(6.0) } else if most == g { (b - r) / apart + 2.0 } else { (r - g) / apart + 4.0 };
    [turn / 6.0, strong, light]
}

fn from_hsl([turn, strong, light]: [f64; 3]) -> Colour {
    let (turn, strong, light) = (turn.rem_euclid(1.0) * 6.0, strong.clamp(0.0, 1.0), light.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * light - 1.0).abs()) * strong;
    let x = c * (1.0 - (turn % 2.0 - 1.0).abs());
    let (r, g, b) = match turn as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let more = light - c / 2.0;
    [r, g, b].map(|part| ((part + more) * 255.0).round() as u8)
}

pub fn mixed(from: Colour, to: Colour, part: f64) -> Colour {
    std::array::from_fn(|at| (f64::from(from[at]) + (f64::from(to[at]) - f64::from(from[at])) * part.clamp(0.0, 1.0)).round() as u8)
}

/// Mixed as light is, which is how tints and shades are meant.
pub fn lit(from: Colour, to: Colour, part: f64) -> Colour {
    let light = |side: u8| (f64::from(side) / 255.0).powf(2.2);
    std::array::from_fn(|at| ((light(from[at]) + (light(to[at]) - light(from[at])) * part.clamp(0.0, 1.0)).powf(1.0 / 2.2) * 255.0).round() as u8)
}

impl Theme {
    pub fn read(theme: Option<&Element>) -> Self {
        let mut own = Self { colours: ORDER.iter().zip(USUAL).map(|(name, colour)| ((*name).to_owned(), colour)).collect(), ..Self::default() };
        let Some(theme) = theme else { return own };
        if let Some(colours) = theme.find("a:clrScheme") {
            for one in colours.elements() {
                let said = one.elements().next().and_then(|said| said.attr("lastClr").or_else(|| said.attr("val"))).and_then(colour);
                if let Some(said) = said {
                    own.colours.insert(one.name.trim_start_matches("a:").into(), said);
                }
            }
        }
        let font = |name: &str| theme.find(name).and_then(|font| font.child("a:latin")).and_then(|font| font.attr("typeface")).filter(|name| !name.is_empty()).map(str::to_owned);
        (own.headings, own.words) = (font("a:majorFont"), font("a:minorFont"));
        own
    }

    /// Slides say which of the colours are for the paper and for the words.
    pub fn with_names(mut self, map: &Element) -> Self {
        self.names = map.attrs.iter().cloned().collect();
        self
    }

    pub fn named(&self, name: &str) -> Option<Colour> {
        let name = match name {
            "phClr" => return None,
            name => self.names.get(name).map_or(name, String::as_str),
        };
        let name = match name {
            "bg1" => "lt1",
            "tx1" => "dk1",
            "bg2" => "lt2",
            "tx2" => "dk2",
            name => name,
        };
        self.colours.get(name).copied()
    }

    /// `+mn-lt` is the font of the theme for ordinary words.
    pub fn font<'a>(&'a self, name: &'a str) -> &'a str {
        match name {
            _ if name.starts_with("+mj") => self.headings.as_deref().unwrap_or("Calibri Light"),
            _ if name.starts_with("+mn") => self.words.as_deref().unwrap_or("Calibri"),
            name => name,
        }
    }

    /// A colour as spreadsheets say it.
    pub fn of_sheet(&self, element: &Element) -> Option<Colour> {
        let plain = if let Some(rgb) = element.attr("rgb") {
            colour(rgb.get(rgb.len().checked_sub(6)?..)?)?
        } else if let Some(at) = element.number("theme") {
            *self.colours.get(*ORDER.get(at as usize)?)?
        } else {
            counted(element.number("indexed")? as usize)?
        };
        let tint = element.number("tint").unwrap_or(0.0);
        if tint == 0.0 {
            return Some(plain);
        }
        let [turn, strong, light] = to_hsl(plain);
        Some(from_hsl([turn, strong, if tint < 0.0 { light * (1.0 + tint) } else { light * (1.0 - tint) + tint }]))
    }

    /// A colour as drawings say it, and how much of it shows. `own` is the colour
    /// that a shape brings to its style.
    pub fn of_drawing(&self, element: &Element, own: Option<Colour>) -> Option<(Colour, f64)> {
        let said = element.attr("val").unwrap_or_default();
        let plain = match element.name.as_str() {
            "a:srgbClr" => colour(said)?,
            "a:schemeClr" => self.named(said).or(own)?,
            "a:sysClr" => element.attr("lastClr").and_then(colour).unwrap_or(if said == "window" { WHITE } else { BLACK }),
            "a:prstClr" => match said {
                "white" => WHITE,
                "red" => [255, 0, 0],
                "green" => [0, 128, 0],
                "blue" => [0, 0, 255],
                "yellow" => [255, 255, 0],
                "gray" | "grey" => [128, 128, 128],
                "orange" => [255, 165, 0],
                _ => BLACK,
            },
            "a:scrgbClr" => ["r", "g", "b"].map(|part| (element.number(part).unwrap_or(0.0) / 100_000.0).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).map(|part| part.round() as u8),
            "a:hslClr" => from_hsl([element.number("hue").unwrap_or(0.0) / 21_600_000.0, element.number("sat").unwrap_or(0.0) / 100_000.0, element.number("lum").unwrap_or(0.0) / 100_000.0]),
            _ => return None,
        };
        let mut colour = plain;
        let mut shows = 1.0;
        for change in element.elements() {
            let by = change.number("val").unwrap_or(100_000.0) / 100_000.0;
            let [turn, strong, light] = to_hsl(colour);
            match change.name.as_str() {
                "a:lumMod" => colour = from_hsl([turn, strong, light * by]),
                "a:lumOff" => colour = from_hsl([turn, strong, light + by]),
                "a:satMod" => colour = from_hsl([turn, strong * by, light]),
                "a:shade" => colour = lit(BLACK, colour, by),
                "a:tint" => colour = lit(WHITE, colour, by),
                "a:alpha" => shows = by,
                _ => {}
            }
        }
        Some((colour, shows))
    }

    /// The first colour inside this element.
    pub fn inside(&self, element: &Element, own: Option<Colour>) -> Option<(Colour, f64)> {
        element.elements().find_map(|colour| self.of_drawing(colour, own))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_of_a_theme() {
        let theme = Theme::read(None);
        assert_eq!(theme.of_sheet(&Element::with("color", &[("rgb", "FF102030")])), Some([16, 32, 48]));
        assert_eq!(theme.of_sheet(&Element::with("color", &[("theme", "1")])), Some(BLACK));
        // "Blue, lighter 80%" as Excel shows it.
        assert_eq!(theme.of_sheet(&Element::with("color", &[("theme", "4"), ("tint", "0.7999816888943144")])), Some([218, 227, 243]));
        assert_eq!(theme.of_sheet(&Element::with("color", &[("indexed", "10")])), Some([255, 0, 0]));
        assert_eq!(from_hsl(to_hsl([12, 200, 99])), [12, 200, 99]);
    }
}
