//! Draws one square from a folder of pieces, to look at and to time:
//! `cargo run --example look-map -- folder z x y picture.ppm`

use companion_map::{Colours, Key, draw, names, near, open, Subject};
use std::{fs, time::Instant};

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [folder, z, x, y, out] = &words[..] else { return println!("folder z x y picture.ppm") };
    let key = Key { z: z.parse().unwrap(), x: x.parse().unwrap(), y: y.parse().unwrap() };
    let source = key.source();
    let bytes = fs::read(format!("{folder}/{}/{}/{}", source.z, source.x, source.y)).unwrap();
    let start = Instant::now();
    let piece = open(&bytes).unwrap();
    println!("read in {:?}", start.elapsed());
    let colours = Colours {
        land: [246, 243, 236], water: [165, 204, 226], wood: [197, 219, 180], grass: [219, 232, 201], building: [226, 216, 202], building_edge: [196, 182, 164], road: [255, 255, 255], road_edge: [178, 172, 162],
        main: [255, 232, 160], main_edge: [176, 142, 70], motorway: [242, 176, 130], path: [138, 104, 72], rail: [96, 100, 108],
    };
    let start = Instant::now();
    let (size, picture) = draw(&piece, key, 1024, &colours);
    println!("drawn in {:?}", start.elapsed());
    let start = Instant::now();
    let all = names(&piece, key);
    println!("{} names in {:?}", all.len(), start.elapsed());
    all.iter().take(25).for_each(|name| println!("  {:?} {} {}", name.class, name.rank, name.text));
    let middle = companion_core::map::Spot::from_flat([(f64::from(key.x) + 0.5) / f64::from(1u32 << key.z), (f64::from(key.y) + 0.5) / f64::from(1u32 << key.z)]);
    for subject in Subject::ALL {
        let found = near([(source, &piece)], middle, 1000.0, subject);
        println!("{}: {} such as {:?}", subject.name(), found.len(), found.iter().take(3).map(|(far, one)| format!("{} {} {far:.0} m", one.what, one.name)).collect::<Vec<_>>());
    }
    let mut file = format!("P6 {size} {size} 255\n").into_bytes();
    file.extend(picture.chunks(4).flat_map(|pixel| &pixel[..3]));
    fs::write(out, file).unwrap();
}
