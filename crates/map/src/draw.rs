//! Draws one square of the map: water, woods, buildings, roads and railways.
//! The names are not drawn here.

use crate::{
    Key,
    piece::{Feature, Layer, Piece, Shape},
};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

type Rgb = [u8; 3];

/// Every colour on the map. The shapes and widths differ as well, so that nothing
/// is told apart by its colour alone.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Colours {
    pub land: Rgb,
    pub water: Rgb,
    pub wood: Rgb,
    pub grass: Rgb,
    pub building: Rgb,
    pub building_edge: Rgb,
    pub road: Rgb,
    pub road_edge: Rgb,
    pub main: Rgb,
    pub main_edge: Rgb,
    pub motorway: Rgb,
    pub path: Rgb,
    pub rail: Rgb,
}

struct Canvas<'a> {
    map: Pixmap,
    key: Key,
    piece: &'a Piece,
    /// Where the piece goes on the picture.
    place: Transform,
    /// The part of the piece that can be seen, with a little around it.
    seen: [f32; 4],
    /// Pixels for each unit of width.
    unit: f32,
}

/// The picture is `size` pixels each way, in red, green, blue and one unused.
/// `size` is brought between 64 and 2048.
pub fn draw(piece: &Piece, key: Key, size: u32, colours: &Colours) -> (u32, Vec<u8>) {
    let size = size.clamp(64, 2048);
    let steps = key.z.saturating_sub(key.source().z);
    let across = (1u32 << steps) as f32;
    let (column, row) = ((key.x % (1 << steps)) as f32, (key.y % (1 << steps)) as f32);
    let scale = size as f32 * across;
    let edge = 0.06 / across;
    let Some(map) = Pixmap::new(size, size) else { return (0, Vec::new()) };
    let mut canvas = Canvas {
        map,
        key,
        piece,
        place: Transform::from_row(scale, 0.0, 0.0, scale, -column * size as f32, -row * size as f32),
        seen: [column / across - edge, row / across - edge, (column + 1.0) / across + edge, (row + 1.0) / across + edge],
        unit: size as f32 / 512.0,
    };
    canvas.map.fill(colour(colours.land));
    canvas.ground(colours);
    canvas.roads(colours);
    (size, canvas.map.take())
}

fn colour([r, g, b]: Rgb) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

fn paint(rgb: Rgb) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(colour(rgb));
    paint
}

/// How a kind of road looks.
#[derive(Clone, Copy)]
struct Road {
    width: f32,
    fill: Rgb,
    edge: Option<Rgb>,
    dash: Option<[f32; 2]>,
}

impl Canvas<'_> {
    fn is_seen(&self, feature: &Feature) -> bool {
        let [left, top, right, bottom] = feature.around;
        right >= self.seen[0] && left <= self.seen[2] && bottom >= self.seen[1] && top <= self.seen[3]
    }

    fn all(&self, layer: &str) -> impl Iterator<Item = (&Layer, &Feature)> {
        self.piece.layer(layer).into_iter().flat_map(|layer| layer.features.iter().map(move |feature| (layer, feature))).filter(|(_, feature)| self.is_seen(feature))
    }

    fn areas(&mut self, layer: &str, rgb: Rgb, edge: Option<Rgb>, wanted: impl Fn(&Layer, &Feature) -> bool) {
        let mut path = PathBuilder::new();
        for (_, feature) in self.all(layer).filter(|(layer, feature)| feature.shape == Shape::Areas && wanted(layer, feature)) {
            trace(&mut path, feature, true);
        }
        let Some(path) = path.finish().and_then(|path| path.transform(self.place)) else { return };
        // The holes go round the other way, so the winding shows what is inside.
        self.map.fill_path(&path, &paint(rgb), FillRule::Winding, Transform::identity(), None);
        if let Some(edge) = edge {
            self.map.stroke_path(&path, &paint(edge), &Stroke { width: self.unit, ..Stroke::default() }, Transform::identity(), None);
        }
    }

    fn lines(&mut self, layer: &str, rgb: Rgb, width: f32, dash: Option<[f32; 2]>, wanted: impl Fn(&Layer, &Feature) -> bool) {
        let mut path = PathBuilder::new();
        for (_, feature) in self.all(layer).filter(|(layer, feature)| feature.shape == Shape::Lines && wanted(layer, feature)) {
            trace(&mut path, feature, false);
        }
        let Some(path) = path.finish().and_then(|path| path.transform(self.place)) else { return };
        let dash = dash.and_then(|dash| StrokeDash::new(dash.map(|part| part * self.unit).to_vec(), 0.0));
        let line_cap = if dash.is_some() { LineCap::Butt } else { LineCap::Round };
        let stroke = Stroke { width: width * self.unit, line_cap, line_join: LineJoin::Round, dash, ..Stroke::default() };
        self.map.stroke_path(&path, &paint(rgb), &stroke, Transform::identity(), None);
    }

    fn ground(&mut self, colours: &Colours) {
        let class = |layer: &Layer, feature: &Feature, list: &[&str]| layer.words(feature, "class").is_some_and(|class| list.contains(&class));
        self.areas("landcover", colours.wood, None, |layer, feature| class(layer, feature, &["wood", "forest"]));
        self.areas("landcover", colours.grass, None, |layer, feature| class(layer, feature, &["grass", "wetland"]));
        if self.key.z > 9 {
            // A national park is too large to colour, so only its edge is drawn.
            self.areas("landuse", colours.grass, None, |layer, feature| class(layer, feature, &["cemetery", "pitch", "playground", "recreation_ground"]));
        }
        self.areas("water", colours.water, None, |layer, feature| layer.words(feature, "brunnel") != Some("tunnel"));
        let river = if self.key.z > 12 { 3.0 } else { 1.6 };
        self.lines("waterway", colours.water, river, None, |layer, feature| class(layer, feature, &["river", "canal"]) && layer.words(feature, "brunnel") != Some("tunnel"));
        if self.key.z > 12 {
            self.lines("waterway", colours.water, 1.5, None, |layer, feature| !class(layer, feature, &["river", "canal"]) && layer.words(feature, "brunnel") != Some("tunnel"));
        }
        if self.key.z > 10 {
            self.lines("aeroway", colours.road_edge, if self.key.z > 13 { 10.0 } else { 3.0 }, None, |layer, feature| class(layer, feature, &["runway"]));
        }
        if self.key.z > 13 {
            let edge = (self.key.z > 14).then_some(colours.building_edge);
            self.areas("building", colours.building, edge, |_, _| true);
        }
    }

    fn roads(&mut self, colours: &Colours) {
        let z = self.key.z;
        // The width at each step from 5 to 18.
        let wide = |list: [f32; 14]| list[usize::from(z.clamp(5, 18) - 5)];
        let plain = |width: f32| Road { width, fill: colours.road, edge: Some(colours.road_edge), dash: None };
        let main = |width: f32, fill: Rgb| Road { width, fill, edge: Some(colours.main_edge), dash: None };
        let kinds: [(&[&str], Road); 8] = [
            (&["path"], Road { width: wide([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.9, 1.4, 1.8, 2.2, 3.0, 4.0]), fill: colours.path, edge: None, dash: Some([5.0, 3.0]) }),
            (&["track", "service", "raceway"], plain(wide([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.6, 3.0, 5.0, 8.0, 13.0]))),
            (&["minor", "busway", "bus_guideway"], plain(wide([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.6, 6.0, 10.0, 16.0, 26.0]))),
            (&["tertiary"], main(wide([0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 1.2, 2.0, 3.0, 5.0, 8.0, 12.0, 19.0, 30.0]), colours.road)),
            (&["secondary"], main(wide([0.0, 0.0, 0.0, 0.6, 1.0, 1.4, 2.0, 3.0, 4.2, 6.0, 9.0, 14.0, 21.0, 32.0]), colours.main)),
            (&["primary"], main(wide([0.0, 0.0, 0.8, 1.1, 1.5, 2.0, 2.8, 3.8, 5.0, 7.0, 10.0, 15.0, 23.0, 34.0]), colours.main)),
            (&["trunk"], main(wide([0.8, 1.0, 1.3, 1.6, 2.0, 2.6, 3.4, 4.4, 5.6, 7.6, 11.0, 16.0, 24.0, 36.0]), colours.main)),
            (&["motorway"], main(wide([1.2, 1.5, 1.8, 2.2, 2.7, 3.4, 4.2, 5.2, 6.6, 8.6, 12.0, 17.0, 26.0, 38.0]), colours.motorway)),
        ];
        // Those on a bridge are drawn over what they cross.
        for bridges in [false, true] {
            for edges in [true, false] {
                if bridges && !edges {
                    self.railways(colours, true);
                }
                for (names, road) in kinds.iter().filter(|(_, road)| road.width > 0.0) {
                    let (width, fill) = match (edges, road.edge) {
                        (true, Some(edge)) if z > 9 => (road.width + if z > 13 { 2.4 } else { 1.6 }, edge),
                        (true, _) => continue,
                        (false, _) => (road.width, road.fill),
                    };
                    let these = |ramps: bool| {
                        move |layer: &Layer, feature: &Feature| {
                            let ramp = layer.number(feature, "ramp") == Some(1.0) && !names.contains(&"path");
                            // A street for people on foot is still a street.
                            let class = if layer.words(feature, "subclass") == Some("pedestrian") { Some("service") } else { layer.words(feature, "class") };
                            ramp == ramps && (layer.words(feature, "brunnel") == Some("bridge")) == bridges && class.is_some_and(|class| names.contains(&class))
                        }
                    };
                    self.lines("transportation", fill, width, road.dash, these(false));
                    // Slip roads are narrower.
                    if z > 11 {
                        self.lines("transportation", fill, width * 0.65, road.dash, these(true));
                    }
                }
                if !bridges && !edges {
                    self.railways(colours, false);
                }
            }
        }
        self.lines("transportation", colours.path, 1.5, Some([7.0, 6.0]), |layer, feature| layer.words(feature, "class") == Some("ferry"));
    }

    /// A line with sleepers across it, as on a paper map.
    fn railways(&mut self, colours: &Colours, bridges: bool) {
        let z = self.key.z;
        if z < 9 {
            return;
        }
        let which = |kind: &'static str| {
            move |layer: &Layer, feature: &Feature| {
                let siding = layer.words(feature, "service").is_some();
                layer.words(feature, "class") == Some(kind) && layer.words(feature, "brunnel") != Some("tunnel") && (layer.words(feature, "brunnel") == Some("bridge")) == bridges && (!siding || z > 14)
            }
        };
        self.lines("transportation", colours.rail, if z > 13 { 2.0 } else { 1.2 }, None, which("rail"));
        if z > 12 {
            self.lines("transportation", colours.rail, if z > 14 { 7.0 } else { 4.5 }, Some([1.6, 9.0]), which("rail"));
        }
        // Trams run along streets, so they are only a thin line.
        if z > 12 {
            self.lines("transportation", colours.rail, 1.1, None, which("transit"));
        }
    }
}

fn trace(path: &mut PathBuilder, feature: &Feature, close: bool) {
    for part in &feature.parts {
        let Some(([x, y], rest)) = part.split_first().filter(|(_, rest)| !rest.is_empty()) else { continue };
        path.move_to(*x, *y);
        rest.iter().for_each(|[x, y]| path.line_to(*x, *y));
        if close {
            path.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open, piece::tests::layer};

    pub const TEST: Colours = Colours {
        land: [250, 250, 250], water: [0, 0, 200], wood: [0, 120, 0], grass: [0, 200, 0], building: [200, 180, 160], building_edge: [90, 80, 70], road: [255, 255, 255], road_edge: [100, 100, 100],
        main: [250, 220, 100], main_edge: [120, 80, 0], motorway: [200, 80, 80], path: [90, 60, 30], rail: [60, 60, 60],
    };

    fn at(picture: &(u32, Vec<u8>), x: f32, y: f32) -> [u8; 3] {
        let (x, y) = ((x * picture.0 as f32) as usize, (y * picture.0 as f32) as usize);
        let start = (y * picture.0 as usize + x) * 4;
        picture.1[start..start + 3].try_into().unwrap()
    }

    #[test]
    fn water_and_roads_are_where_they_should_be() {
        let zig = |value: i64| ((value << 1) ^ (value >> 63)) as u64;
        // The left half is a lake, and a motorway goes across the middle.
        let lake = [1 << 3 | 1, 0, 0, 3 << 3 | 2, zig(2048), 0, 0, zig(4096), zig(-2048), 0, 1 << 3 | 7];
        let road = [1 << 3 | 1, zig(0), zig(2048), 1 << 3 | 2, zig(4096), 0];
        let piece = open(&[layer("water", 3, &lake, &[("class", "lake")]), layer("transportation", 2, &road, &[("class", "motorway")])].concat()).unwrap();
        let whole = draw(&piece, Key { z: 14, x: 6, y: 5 }, 256, &TEST);
        assert_eq!((at(&whole, 0.25, 0.25), at(&whole, 0.75, 0.25), at(&whole, 0.75, 0.5)), (TEST.water, TEST.land, TEST.motorway));
        // The top right quarter of the same piece, one step closer.
        let quarter = draw(&piece, Key { z: 15, x: 13, y: 10 }, 256, &TEST);
        assert_eq!((at(&quarter, 0.1, 0.5), at(&quarter, 0.5, 0.995)), (TEST.land, TEST.motorway));
        assert_eq!(at(&draw(&piece, Key { z: 15, x: 12, y: 10 }, 256, &TEST), 0.9, 0.5), TEST.water);
    }
}
