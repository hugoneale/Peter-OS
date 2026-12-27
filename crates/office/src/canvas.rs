//! What pages are drawn on: the screen, or a PDF to be printed. Everything is
//! measured in points, 72 to an inch, and down is larger.

use crate::fonts::Face;
use image::RgbaImage;
use std::{
    cell::RefCell,
    io::Cursor,
    rc::Rc,
};
use tiny_skia::{FillRule, IntSize, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, StrokeDash, Transform};

pub type Colour = [u8; 3];

pub const BLACK: Colour = [0, 0, 0];
pub const WHITE: Colour = [255, 255, 255];

/// Left, top, width and height, in points.
pub type Area = [f64; 4];

/// A picture that is in a document.
pub struct Picture {
    pub pixels: RgbaImage,
    bytes: Vec<u8>,
    /// The last size it was drawn at, which is nearly always the next one too.
    sized: RefCell<Option<Rc<Pixmap>>>,
}

impl Picture {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(20_000), Some(20_000), Some(500_000_000));
        reader.limits(limits);
        let mut pixels = reader.decode().ok()?.into_rgba8();
        // Far more than a screen or paper can show.
        if pixels.width().max(pixels.height()) > 4000 {
            let part = 4000.0 / f64::from(pixels.width().max(pixels.height()));
            let size = [pixels.width(), pixels.height()].map(|side| ((f64::from(side) * part) as u32).max(1));
            pixels = image::imageops::thumbnail(&pixels, size[0], size[1]);
        }
        Some(Self { pixels, bytes: bytes.into(), sized: RefCell::default() })
    }

    /// What has been drawn, as a picture of its own.
    pub fn of(screen: Screen) -> Option<Self> {
        let pixels = RgbaImage::from_raw(screen.pixmap.width(), screen.pixmap.height(), screen.pixmap.take())?;
        let mut bytes = Vec::new();
        pixels.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
        Some(Self { pixels, bytes, sized: RefCell::default() })
    }

    pub fn size(&self) -> (u32, u32) {
        self.pixels.dimensions()
    }

    /// Only the part that shows, at the size it is drawn at.
    fn at_size(&self, crop: [f64; 4], width: u32, height: u32) -> Option<Rc<Pixmap>> {
        if let Some(ready) = self.sized.borrow().as_ref().filter(|ready| (ready.width(), ready.height()) == (width, height) && crop == [0.0; 4]) {
            return Some(ready.clone());
        }
        let (whole_w, whole_h) = (f64::from(self.pixels.width()), f64::from(self.pixels.height()));
        let [left, top, right, bottom] = crop.map(|side| side.clamp(0.0, 0.99));
        let (x, y) = ((left * whole_w) as u32, (top * whole_h) as u32);
        let (w, h) = ((whole_w * (1.0 - left - right)).max(1.0) as u32, (whole_h * (1.0 - top - bottom)).max(1.0) as u32);
        let part = image::imageops::crop_imm(&self.pixels, x.min(self.pixels.width() - 1), y.min(self.pixels.height() - 1), w, h);
        let part = if width < w && height < h { image::imageops::thumbnail(&*part, width, height) } else { image::imageops::resize(&*part, width, height, image::imageops::FilterType::Triangle) };
        let mut data = part.into_raw();
        for pixel in data.as_chunks_mut::<4>().0.iter_mut().filter(|pixel| pixel[3] < 255) {
            let see = u16::from(pixel[3]);
            for part in &mut pixel[..3] {
                *part = (u16::from(*part) * see / 255) as u8;
            }
        }
        let ready = Rc::new(Pixmap::from_vec(data, IntSize::from_wh(width, height)?)?);
        if crop == [0.0; 4] {
            *self.sized.borrow_mut() = Some(ready.clone());
        }
        Some(ready)
    }
}

/// One letter drawn at one size.
pub struct Stamp {
    left: i32,
    top: i32,
    width: u32,
    ink: Vec<u8>,
}

/// A letter's shape, how far along it is, and the letter itself.
pub type Glyph = (u16, f64, char);

pub trait Canvas {
    fn rect(&mut self, area: Area, colour: Colour);
    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, colour: Colour, dash: Option<[f64; 2]>);
    /// Letters on a line at `y`, each at its own place across.
    fn letters(&mut self, face: &Face, size: f64, glyphs: &[Glyph], y: f64, colour: Colour);
    fn shape(&mut self, path: &Path, fill: Option<Colour>, edge: Option<(Colour, f64, bool)>);
    /// `crop` is how much of each side is left out: left, top, right and bottom.
    fn picture(&mut self, picture: &Picture, area: Area, crop: [f64; 4]);
    /// Turns what is drawn next, in degrees about a point, until `back`.
    fn turn(&mut self, degrees: f64, about: (f64, f64), across: bool, down: bool);
    fn back(&mut self);
    fn within(&mut self, area: Option<Area>);
}

pub struct Screen {
    pub pixmap: Pixmap,
    base: Transform,
    turned: Vec<Transform>,
    clip: Option<(Area, Option<Mask>)>,
}

impl Screen {
    /// `left` and `top` are the corner that is shown, and `scale` is how many
    /// pixels there are in a point.
    pub fn new(width: u32, height: u32, left: f64, top: f64, scale: f64, paper: Colour) -> Option<Self> {
        let mut pixmap = Pixmap::new(width, height)?;
        pixmap.fill(tiny_skia::Color::from_rgba8(paper[0], paper[1], paper[2], 255));
        // Added in double precision, because a long document is further down than f32 can tell.
        let base = Transform::from_row(scale as f32, 0.0, 0.0, scale as f32, (-left * scale) as f32, (-top * scale) as f32);
        Some(Self { pixmap, base, turned: Vec::new(), clip: None })
    }

    fn now(&self) -> Transform {
        self.turned.last().copied().unwrap_or(self.base)
    }

    fn mask(&mut self) -> Option<&Mask> {
        let (width, height, base) = (self.pixmap.width(), self.pixmap.height(), self.base);
        let (area, mask) = self.clip.as_mut()?;
        if mask.is_none() {
            let mut made = Mask::new(width, height)?;
            made.fill_path(&PathBuilder::from_rect(rect_of(*area)?), FillRule::Winding, false, base);
            *mask = Some(made);
        }
        mask.as_ref()
    }

    /// The pixels that may be drawn on: left, top, right and bottom.
    fn limits(&self) -> [i32; 4] {
        let whole = [0, 0, self.pixmap.width() as i32, self.pixmap.height() as i32];
        let Some(([x, y, w, h], _)) = &self.clip else { return whole };
        let (scale, left, top) = (f64::from(self.base.sx), f64::from(self.base.tx), f64::from(self.base.ty));
        let at = |place: f64, start: f64| (place * scale + start).round() as i32;
        [at(*x, left).max(0), at(*y, top).max(0), at(x + w, left).min(whole[2]), at(y + h, top).min(whole[3])]
    }
}

fn rect_of([x, y, w, h]: Area) -> Option<Rect> {
    Rect::from_xywh(x as f32, y as f32, (w as f32).max(0.001), (h as f32).max(0.001))
}

fn paint(colour: Colour) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(colour[0], colour[1], colour[2], 255);
    paint.anti_alias = true;
    paint
}

impl Canvas for Screen {
    fn rect(&mut self, area: Area, colour: Colour) {
        let Some(rect) = rect_of(area) else { return };
        let now = self.now();
        if !self.turned.is_empty() {
            return self.pixmap.fill_path(&PathBuilder::from_rect(rect), &paint(colour), FillRule::Winding, now, None);
        }
        // On whole pixels, so that edges are sharp and nothing thin is lost.
        let limits = self.limits();
        let edge = |place: f64, start: f32| (place * f64::from(now.sx) + f64::from(start)).round() as i32;
        let (left, top) = (edge(area[0], now.tx), edge(area[1], now.ty));
        let (right, bottom) = (edge(area[0] + area[2], now.tx).max(left + 1), edge(area[1] + area[3], now.ty).max(top + 1));
        let (left, top, right, bottom) = (left.max(limits[0]), top.max(limits[1]), right.min(limits[2]), bottom.min(limits[3]));
        if right <= left || bottom <= top {
            return;
        }
        let width = self.pixmap.width() as usize;
        let data = self.pixmap.data_mut();
        for y in top as usize..bottom as usize {
            for pixel in data[(y * width + left as usize) * 4..(y * width + right as usize) * 4].as_chunks_mut::<4>().0 {
                *pixel = [colour[0], colour[1], colour[2], 255];
            }
        }
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, colour: Colour, dash: Option<[f64; 2]>) {
        let thin = 1.0 / f64::from(self.base.sx);
        let width = width.max(thin);
        let straight = from.0 == to.0 || from.1 == to.1;
        if straight && self.turned.is_empty() {
            let (x, y) = (from.0.min(to.0), from.1.min(to.1));
            let (across, down) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
            let is_across = from.1 == to.1;
            let length = if is_across { across } else { down };
            let [on, off] = dash.unwrap_or([length.max(0.01), 1.0]).map(|part| part.max(thin));
            let mut at = 0.0;
            while at < length {
                let part = on.min(length - at);
                self.rect(if is_across { [x + at, y - width / 2.0, part, width] } else { [x - width / 2.0, y + at, width, part] }, colour);
                at += on + off;
            }
            return;
        }
        let mut path = PathBuilder::new();
        path.move_to(from.0 as f32, from.1 as f32);
        path.line_to(to.0 as f32, to.1 as f32);
        if let Some(path) = path.finish() {
            self.shape(&path, None, Some((colour, width, dash.is_some())));
        }
    }

    fn letters(&mut self, face: &Face, size: f64, glyphs: &[Glyph], y: f64, colour: Colour) {
        let now = self.now();
        let pixels = size * f64::from(self.base.sx);
        if !self.turned.is_empty() || pixels > 160.0 {
            let paint = paint(colour);
            for (glyph, x, _) in glyphs {
                if let Some(path) = face.path(*glyph) {
                    let place = now.pre_concat(Transform::from_row(size as f32, 0.0, 0.0, size as f32, *x as f32, y as f32));
                    let mask = if self.clip.is_some() { self.mask().cloned() } else { None };
                    self.pixmap.fill_path(&path, &paint, FillRule::Winding, place, mask.as_ref());
                }
            }
            return;
        }
        let limits = self.limits();
        let line = (y * f64::from(now.sy) + f64::from(now.ty)).round() as i32;
        let width = self.pixmap.width() as usize;
        for (glyph, x, _) in glyphs {
            let across = x * f64::from(now.sx) + f64::from(now.tx);
            if across < f64::from(limits[0]) - pixels * 3.0 || across > f64::from(limits[2]) + pixels {
                continue;
            }
            let whole = across.floor();
            let quarter = ((across - whole) * 4.0) as u8;
            let Some(stamp) = stamp(face, *glyph, pixels as f32, quarter) else { continue };
            let (left, top) = (whole as i32 + stamp.left, line + stamp.top);
            let data = self.pixmap.data_mut();
            for (row, ink) in stamp.ink.chunks_exact(stamp.width as usize).enumerate() {
                let y = top + row as i32;
                if y < limits[1] || y >= limits[3] {
                    continue;
                }
                for (column, ink) in ink.iter().enumerate().filter(|(_, ink)| **ink > 0) {
                    let x = left + column as i32;
                    if x < limits[0] || x >= limits[2] {
                        continue;
                    }
                    let at = (y as usize * width + x as usize) * 4;
                    let ink = u32::from(*ink);
                    for (part, colour) in data[at..at + 3].iter_mut().zip(colour) {
                        *part = ((u32::from(*part) * (255 - ink) + u32::from(colour) * ink + 127) / 255) as u8;
                    }
                }
            }
        }
    }

    fn shape(&mut self, path: &Path, fill: Option<Colour>, edge: Option<(Colour, f64, bool)>) {
        let now = self.now();
        let mask = if self.clip.is_some() { self.mask().cloned() } else { None };
        if let Some(colour) = fill {
            self.pixmap.fill_path(path, &paint(colour), FillRule::EvenOdd, now, mask.as_ref());
        }
        if let Some((colour, width, dashed)) = edge {
            let width = (width as f32).max(0.75 / self.base.sx);
            let dash = dashed.then(|| StrokeDash::new(vec![width * 3.0, width * 2.0], 0.0)).flatten();
            self.pixmap.stroke_path(path, &paint(colour), &Stroke { width, dash, ..Stroke::default() }, now, mask.as_ref());
        }
    }

    fn picture(&mut self, picture: &Picture, area: Area, crop: [f64; 4]) {
        let now = self.now();
        let scale = f64::from(self.base.sx);
        let [width, height] = [area[2], area[3]].map(|side| (side * scale).round().clamp(1.0, 6000.0) as u32);
        let Some(ready) = picture.at_size(crop, width, height) else { return };
        let mask = if self.clip.is_some() { self.mask().cloned() } else { None };
        let place = if self.turned.is_empty() {
            let at = |place: f64, start: f32| (place * scale + f64::from(start)).round() as f32;
            Transform::from_translate(at(area[0], now.tx), at(area[1], now.ty))
        } else {
            let across = (area[2] / f64::from(width)) as f32;
            let down = (area[3] / f64::from(height)) as f32;
            now.pre_concat(Transform::from_row(across, 0.0, 0.0, down, area[0] as f32, area[1] as f32))
        };
        let quality = if self.turned.is_empty() { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
        self.pixmap.draw_pixmap(0, 0, ready.as_ref().as_ref(), &PixmapPaint { quality, ..PixmapPaint::default() }, place, mask.as_ref());
    }

    fn turn(&mut self, degrees: f64, about: (f64, f64), across: bool, down: bool) {
        let (x, y) = (about.0 as f32, about.1 as f32);
        let flip = Transform::from_translate(x, y).pre_scale(if across { -1.0 } else { 1.0 }, if down { -1.0 } else { 1.0 }).pre_translate(-x, -y);
        self.turned.push(self.now().pre_concat(Transform::from_rotate_at(degrees as f32, x, y)).pre_concat(flip));
    }

    fn back(&mut self) {
        self.turned.pop();
    }

    fn within(&mut self, area: Option<Area>) {
        self.clip = area.map(|area| (area, None));
    }
}

fn stamp(face: &Face, glyph: u16, size: f32, quarter: u8) -> Option<Rc<Stamp>> {
    let key = (glyph, size.to_bits(), quarter);
    if let Some(ready) = face.masks.borrow().get(&key) {
        return Some(ready.clone());
    }
    let path = face.path(glyph)?;
    let bounds = path.bounds();
    let shift = f32::from(quarter) / 4.0 + 0.125;
    let (left, top) = ((bounds.left() * size + shift).floor() - 1.0, (bounds.top() * size).floor() - 1.0);
    let (width, height) = ((bounds.right() * size + shift).ceil() + 1.0 - left, (bounds.bottom() * size).ceil() + 1.0 - top);
    let mut mask = Mask::new(width as u32, height as u32)?;
    mask.fill_path(&path, FillRule::Winding, true, Transform::from_row(size, 0.0, 0.0, size, shift - left, -top));
    let made = Rc::new(Stamp { left: left as i32, top: top as i32, width: width as u32, ink: mask.data().to_vec() });
    let mut all = face.masks.borrow_mut();
    if all.len() > 6000 {
        all.clear();
    }
    all.insert(key, made.clone());
    Some(made)
}

/// A page of a PDF.
pub struct Paper<'a, 'b> {
    pub surface: &'a mut krilla::surface::Surface<'b>,
    clipped: bool,
}

impl<'a, 'b> Paper<'a, 'b> {
    pub fn new(surface: &'a mut krilla::surface::Surface<'b>) -> Self {
        Self { surface, clipped: false }
    }

    fn fill(&mut self, colour: Option<Colour>) {
        self.surface.set_fill(colour.map(|[r, g, b]| krilla::paint::Fill { paint: krilla::color::rgb::Color::new(r, g, b).into(), ..Default::default() }));
    }

    fn edge(&mut self, edge: Option<(Colour, f64, Option<[f64; 2]>)>) {
        self.surface.set_stroke(edge.map(|([r, g, b], width, dash)| krilla::paint::Stroke {
            paint: krilla::color::rgb::Color::new(r, g, b).into(),
            width: width.max(0.25) as f32,
            dash: dash.map(|parts| krilla::paint::StrokeDash { array: parts.map(|part| part as f32).to_vec(), offset: 0.0 }),
            ..Default::default()
        }));
    }
}

fn paper_path(path: &Path) -> Option<krilla::geom::Path> {
    let mut made = krilla::geom::PathBuilder::new();
    for part in path.segments() {
        match part {
            tiny_skia::PathSegment::MoveTo(at) => made.move_to(at.x, at.y),
            tiny_skia::PathSegment::LineTo(at) => made.line_to(at.x, at.y),
            tiny_skia::PathSegment::QuadTo(by, at) => made.quad_to(by.x, by.y, at.x, at.y),
            tiny_skia::PathSegment::CubicTo(a, b, at) => made.cubic_to(a.x, a.y, b.x, b.y, at.x, at.y),
            tiny_skia::PathSegment::Close => made.close(),
        }
    }
    made.finish()
}

impl Canvas for Paper<'_, '_> {
    fn rect(&mut self, area: Area, colour: Colour) {
        if let Some(rect) = rect_of(area) {
            self.shape(&PathBuilder::from_rect(rect), Some(colour), None);
        }
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, colour: Colour, dash: Option<[f64; 2]>) {
        let mut path = krilla::geom::PathBuilder::new();
        path.move_to(from.0 as f32, from.1 as f32);
        path.line_to(to.0 as f32, to.1 as f32);
        if let Some(path) = path.finish() {
            self.fill(None);
            self.edge(Some((colour, width, dash)));
            self.surface.draw_path(&path);
        }
    }

    fn letters(&mut self, face: &Face, size: f64, glyphs: &[Glyph], y: f64, colour: Colour) {
        let (Some(font), Some(first)) = (face.print(), glyphs.first()) else { return };
        self.fill(Some(colour));
        self.edge(None);
        let mut text = String::new();
        let mut made = Vec::new();
        for (index, (glyph, x, letter)) in glyphs.iter().enumerate() {
            let from = text.len();
            text.push(*letter);
            let wide = glyphs.get(index + 1).map_or_else(|| face.glyph(*letter).map_or(0.5, |(_, wide)| wide), |next| (next.1 - x) / size);
            made.push(krilla::text::KrillaGlyph::new(krilla::text::GlyphId::new(u32::from(*glyph)), wide as f32, 0.0, 0.0, 0.0, from..text.len(), None));
        }
        self.surface.draw_glyphs(krilla::geom::Point::from_xy(first.1 as f32, y as f32), &made, font, &text, size as f32, false);
    }

    fn shape(&mut self, path: &Path, fill: Option<Colour>, edge: Option<(Colour, f64, bool)>) {
        if let Some(path) = paper_path(path).filter(|_| fill.is_some() || edge.is_some()) {
            self.fill(fill);
            self.edge(edge.map(|(colour, width, dashed)| (colour, width, dashed.then_some([width * 3.0, width * 2.0]))));
            self.surface.draw_path(&path);
        }
    }

    fn picture(&mut self, picture: &Picture, area: Area, crop: [f64; 4]) {
        // As it came, when it can be, so that photographs stay small and clear.
        let whole = crop == [0.0; 4];
        let image = if whole && picture.bytes.starts_with(&[0xff, 0xd8]) { krilla::image::Image::from_jpeg(picture.bytes.clone().into(), true).ok() } else { None };
        let image = image.unwrap_or_else(|| {
            let (w, h) = picture.size();
            let [left, top, right, bottom] = crop.map(|side| side.clamp(0.0, 0.99));
            let (x, y) = ((left * f64::from(w)) as u32, (top * f64::from(h)) as u32);
            let size = |side: u32, off: f64| ((f64::from(side) * (1.0 - off)) as u32).max(1);
            let part = image::imageops::crop_imm(&picture.pixels, x.min(w - 1), y.min(h - 1), size(w, left + right), size(h, top + bottom)).to_image();
            let (w, h) = part.dimensions();
            krilla::image::Image::from_rgba8(part.into_raw(), w, h)
        });
        if let Some(size) = krilla::geom::Size::from_wh(area[2] as f32, area[3] as f32) {
            self.surface.push_transform(&krilla::geom::Transform::from_translate(area[0] as f32, area[1] as f32));
            self.surface.draw_image(image, size);
            self.surface.pop();
        }
    }

    fn turn(&mut self, degrees: f64, about: (f64, f64), across: bool, down: bool) {
        let (x, y) = (about.0 as f32, about.1 as f32);
        let flip = Transform::from_translate(x, y).pre_scale(if across { -1.0 } else { 1.0 }, if down { -1.0 } else { 1.0 }).pre_translate(-x, -y);
        let all = Transform::from_rotate_at(degrees as f32, x, y).pre_concat(flip);
        self.surface.push_transform(&krilla::geom::Transform::from_row(all.sx, all.ky, all.kx, all.sy, all.tx, all.ty));
    }

    fn back(&mut self) {
        self.surface.pop();
    }

    fn within(&mut self, area: Option<Area>) {
        if std::mem::take(&mut self.clipped) {
            self.surface.pop();
        }
        if let Some(path) = area.and_then(rect_of).and_then(|rect| paper_path(&PathBuilder::from_rect(rect))) {
            self.surface.push_clip_path(&path, &krilla::paint::FillRule::NonZero);
            self.clipped = true;
        }
    }
}
