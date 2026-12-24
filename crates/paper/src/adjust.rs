//! Changes to the colours of a page.

use image::RgbImage;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Ink {
    #[default]
    AsItIs,
    /// Pale words become dark ones. Colours stay.
    Stronger,
    /// No colours, and no pale greys.
    BlackOnly,
}

/// Darkens everything that is not paper.
pub fn stronger(page: &mut RgbImage) {
    let darker: Vec<u8> = (0..=255u32).map(|c| if c > 238 { 255 } else { 255 - ((255 - c) * 21 / 10).min(255) as u8 }).collect();
    for value in page.iter_mut() {
        *value = darker[usize::from(*value)];
    }
}

pub fn black_only(page: &mut RgbImage) {
    for pixel in page.pixels_mut() {
        let [r, g, b] = pixel.0.map(u32::from);
        let light = (r * 299 + g * 587 + b * 114) / 1000;
        let light = if light > 225 { 255 } else { 255 - ((255 - light) * 24 / 10).min(255) };
        pixel.0 = [light as u8; 3];
    }
}

/// Light words on a dark page. Colours keep their hue, so a red line stays red.
pub fn dark(page: &mut RgbImage) {
    for pixel in page.pixels_mut() {
        let [r, g, b] = pixel.0.map(i32::from);
        let shift = 255 - r.max(g).max(b) - r.min(g).min(b);
        // Not quite black, which is easier on the eyes.
        pixel.0 = [r, g, b].map(|c| (18 + (c + shift).clamp(0, 255) * 237 / 255) as u8);
    }
}

/// Moves the difference between red and green, which many people can't see, into
/// blue and brightness, which they can. (The method of Fidaner, Lin and Ozguven.)
pub fn colours_apart(page: &mut RgbImage) {
    for pixel in page.pixels_mut() {
        let [r, g, b] = pixel.0.map(f32::from);
        if (r - g).abs() < 12.0 {
            continue;
        }
        // How the pixel looks without the green receptors.
        let seen_r = 0.625 * r + 0.375 * g;
        let seen_g = 0.7 * r + 0.3 * g;
        let (lost_r, lost_g) = (r - seen_r, g - seen_g);
        let green = g + 0.7 * lost_r + lost_g;
        let blue = b + 0.7 * lost_r + 0.7 * lost_g + 0.6 * (r - g);
        pixel.0 = [r, green, blue].map(|c| c.clamp(0.0, 255.0) as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn one(colour: [u8; 3], change: fn(&mut RgbImage)) -> [u8; 3] {
        let mut page = RgbImage::from_pixel(1, 1, Rgb(colour));
        change(&mut page);
        page.get_pixel(0, 0).0
    }

    #[test]
    fn pale_words_become_dark_and_paper_stays_white() {
        assert_eq!(one([255; 3], stronger), [255; 3]);
        assert!(one([170; 3], stronger)[0] < 90);
        assert_eq!(one([140, 20, 20], black_only), [0; 3]);
        assert_eq!(one([250; 3], black_only), [255; 3]);
        assert_eq!(one([255; 3], dark), [18; 3]);
        assert_eq!(one([0; 3], dark), [255; 3]);
    }

    #[test]
    fn red_and_green_become_different_for_people_who_mix_them_up() {
        // The part of a colour that is still seen: brightness and blue.
        let seen = |[r, g, b]: [u8; 3]| (0.66 * f32::from(r) + 0.34 * f32::from(g), f32::from(b));
        let apart = |a, b| {
            let ((l1, b1), (l2, b2)) = (seen(a), seen(b));
            (l1 - l2).abs() + (b1 - b2).abs()
        };
        let (red, green) = ([200, 60, 40], [70, 150, 40]);
        assert!(apart(one(red, colours_apart), one(green, colours_apart)) > apart(red, green) + 40.0);
        assert_eq!(one([90; 3], colours_apart), [90; 3]);
    }
}
