//! Prints the faces in raw pictures: `look width height file.rgb ...`
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut all = Vec::new();
    for one in args.as_chunks::<3>().0 {
        let picture = companion_sense::faces::Picture { width: one[0].parse().unwrap(), height: one[1].parse().unwrap(), rgb: std::fs::read(&one[2]).unwrap() };
        let start = std::time::Instant::now();
        let faces = companion_sense::faces::faces(&picture);
        println!("{} {} faces {:?}", one[2], faces.len(), start.elapsed());
        for face in faces {
            println!("  {:?} {:?}", face.place, &face.numbers[..6]);
            all.push((one[2].clone(), face));
        }
    }
    for (at, a) in all.iter().enumerate() {
        println!("{} {}", a.0, all.iter().map(|b| format!("{:.2}", a.1.distance(&b.1))).collect::<Vec<_>>().join(" "));
        let _ = at;
    }
}
