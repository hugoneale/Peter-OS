//! Tries the slow changes on a picture of your own, and says how long they take:
//! `cargo run --release -p companion_picture --example try-changes -- in.jpg folder [x y width]`
//! The three numbers rub out one round place, in parts of the picture.

use companion_picture::{Behind, Brush, Changes, Deep, How, advice, level, read};
use std::{path::Path, time::Instant};

fn main() {
    let said: Vec<String> = std::env::args().skip(1).collect();
    let (from, to) = (Path::new(&said[0]), Path::new(&said[1]));
    let (picture, small) = (read(from, u32::MAX).expect("a picture"), read(from, 1100).expect("a picture"));
    println!("{:?}, {:?}, level by {:?}", picture.dimensions(), advice(&small), level(&small));
    let deep = |deep: Deep| Changes { deep, ..Changes::default() };
    let behind = |how| deep(Deep { behind: Behind { how, ..Behind::default() }, ..Deep::default() });
    let mut all = vec![("better", Changes { better: 100, ..Changes::default() }), ("blur", behind(How::Blur)), ("away", behind(How::Away))];
    if let [x, y, width] = said[2..].iter().map(|text| text.parse::<f32>().expect("a number")).collect::<Vec<_>>()[..] {
        all.push(("gone", deep(Deep { gone: vec![Brush { spots: vec![(x, y)], width }], ..Deep::default() })));
    }
    for (name, changes) in all {
        let start = Instant::now();
        let shown = changes.apply(&small, &small);
        let first = start.elapsed();
        let whole = changes.apply(&picture, &small);
        println!("{name}: {first:?} on the screen, {:?} to save", start.elapsed() - first);
        shown.save(to.join(format!("{name}-shown.png"))).expect("room to save");
        image::imageops::thumbnail(&whole, shown.width(), shown.height()).save(to.join(format!("{name}-saved.png"))).expect("room to save");
    }
}
