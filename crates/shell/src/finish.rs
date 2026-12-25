//! What makes the Paper theme look like paper. Pages draw the same plain boxes
//! as in every other theme. When a frame is finished, this gives those boxes the
//! grain of paper and cloth, squarer corners and a soft shadow, so no page has to
//! know about it. The two textures are made once, and repeated by the graphics card.

use crate::theme::Look;
use eframe::egui::{
    self, Color32, ColorImage, Context, CornerRadius, LayerId, Rect, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, TextureWrapMode,
    epaint::{Brush, RectShape},
    pos2, vec2,
};
use std::sync::Arc;

/// How many points one texture covers before it starts again.
const TILE: usize = 512;
/// The roundest corner that still looks cut from paper.
const CORNER: u8 = 4;

pub struct Finish {
    paper: TextureHandle,
    cloth: TextureHandle,
}

/// The same numbers every time, so that the paper never changes.
fn noise(x: usize, y: usize, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65_535.0 - 0.5
}

/// Soft patches, `cell` points across, that meet themselves at the edges.
fn patches(x: usize, y: usize, cell: usize, seed: u32) -> f32 {
    let around = TILE / cell;
    let (left, top) = (x / cell, y / cell);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (across, down) = (ease((x % cell) as f32 / cell as f32), ease((y % cell) as f32 / cell as f32));
    let at = |i: usize, j: usize| noise((left + i) % around, (top + j) % around, seed);
    let upper = at(0, 0) + (at(1, 0) - at(0, 0)) * across;
    let lower = at(0, 1) + (at(1, 1) - at(0, 1)) * across;
    upper + (lower - upper) * down
}

/// How far the darkest part of a texture is below white. Words are checked
/// against colours darkened by this much.
pub const DEPTH: f32 = 0.06;

fn paper() -> ColorImage {
    grain(|x, y| 0.2 * patches(x, y, 64, 1) + 0.15 * patches(x, y, 16, 2) + 0.35 * patches(x, y, 4, 3) + 0.5 * noise(x, y, 4))
}

/// Threads across and down, as on the cover of a book.
fn cloth() -> ColorImage {
    grain(|x, y| {
        let thread = if (x / 2 + y / 2) % 2 == 0 { 0.3 } else { -0.3 };
        thread + 0.35 * noise(x / 2, y / 8, 5) + 0.35 * noise(x / 8, y / 2, 6) + 0.2 * patches(x, y, 32, 7)
    })
}

fn grain(height: impl Fn(usize, usize) -> f32) -> ColorImage {
    let dots = (0..TILE * TILE).map(|index| {
        let height = height(index % TILE, index / TILE).clamp(-0.5, 0.5);
        Color32::from_gray((255.0 * (1.0 - DEPTH * (0.5 - height))).round() as u8)
    });
    ColorImage::new([TILE, TILE], dots.collect())
}

impl Finish {
    pub fn new(ctx: &Context) -> Self {
        let repeated = TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR };
        Self { paper: ctx.load_texture("paper", paper(), repeated), cloth: ctx.load_texture("cloth", cloth(), repeated) }
    }

    /// Finishes everything drawn so far in this frame.
    pub fn apply(&self, ctx: &Context, look: &Look) {
        let mut layers: Vec<LayerId> = ctx.memory(|memory| memory.layer_ids().collect());
        if !layers.contains(&LayerId::background()) {
            layers.push(LayerId::background());
        }
        ctx.graphics_mut(|graphics| {
            for layer in layers {
                let Some(list) = graphics.get_mut(layer) else { continue };
                for index in 0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(index), |drawn| self.shape(&mut drawn.shape, look));
                }
            }
        });
    }

    fn shape(&self, shape: &mut Shape, look: &Look) {
        match shape {
            Shape::Vec(all) => all.iter_mut().for_each(|one| self.shape(one, look)),
            Shape::Rect(sheet) => {
                if let Some(more) = self.sheet(sheet, look) {
                    *shape = Shape::Vec(more);
                }
            }
            _ => {}
        }
    }

    /// Changes one box, and says if it needs others with it.
    fn sheet(&self, sheet: &mut RectShape, look: &Look) -> Option<Vec<Shape>> {
        let (rect, size) = (sheet.rect, sheet.rect.size());
        // A box as round as it is tall is meant to be round, as a switch is.
        let round = sheet.corner_radius;
        if f32::from(round.nw.max(round.se)) < 0.4 * size.min_elem() {
            let cut = |corner: u8| corner.min(CORNER);
            sheet.corner_radius = CornerRadius { nw: cut(round.nw), ne: cut(round.ne), sw: cut(round.sw), se: cut(round.se) };
        }
        if sheet.brush.is_some() || sheet.blur_width > 0.0 || size.min_elem() < 30.0 {
            return None;
        }
        let is = |fill: Color32| Look::shades(fill).contains(&sheet.fill);
        let grain = |texture: &TextureHandle, from: Rect| {
            let part = |at: egui::Pos2| pos2(at.x / TILE as f32, at.y / TILE as f32);
            Some(Arc::new(Brush { fill_texture_id: texture.id(), uv: Rect::from_min_max(part(from.min), part(from.max)) }))
        };
        // A box with a texture can't have an edge as well, so that is one more box.
        let edge = RectShape::stroke(rect, sheet.corner_radius, sheet.stroke, sheet.stroke_kind);
        let mut all: Vec<Shape> = Vec::new();
        let mut line = None;
        if is(look.rail) || is(look.accent) {
            sheet.brush = grain(&self.cloth, rect);
            if is(look.accent) && size.y >= 50.0 && size.x >= 90.0 {
                // A fine line inside the edge, as on an enamel sign.
                line = Some(RectShape::stroke(rect.shrink(4.0), 2, Stroke::new(1.0, look.on_accent.gamma_multiply(0.6)), StrokeKind::Inside));
            }
        } else if sheet.fill == look.background || sheet.fill == look.navigation && size.x > 600.0 {
            sheet.brush = grain(&self.paper, rect);
        } else if is(look.surface) {
            // The grain belongs to the sheet, so it moves with it.
            sheet.brush = grain(&self.paper, Rect::from_min_size(pos2(0.0, 0.0), size));
            if sheet.stroke.width > 0.0 && size.y >= 40.0 {
                for (down, blur, dark) in [(3.0, 9.0, 44), (1.0, 2.0, 40)] {
                    let mut under = RectShape::filled(rect.translate(vec2(0.0, down)), CORNER, Color32::from_rgba_unmultiplied(58, 40, 16, dark));
                    under.blur_width = blur;
                    all.push(under.into());
                }
            }
        } else {
            return None;
        }
        sheet.stroke = Stroke::NONE;
        all.push(sheet.clone().into());
        if edge.stroke.width > 0.0 {
            all.push(edge.into());
        }
        all.extend(line.map(Shape::from));
        Some(all)
    }
}
