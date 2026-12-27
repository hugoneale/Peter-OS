use super::*;
use image::{DynamicImage, Rgba};

/// Red at the top left, green at the top right, blue at the bottom left.
fn picture() -> RgbaImage {
    RgbaImage::from_fn(40, 20, |x, y| match (x < 20, y < 10) {
        (true, true) => Rgba([200, 30, 30, 255]),
        (false, true) => Rgba([30, 200, 30, 255]),
        (true, false) => Rgba([30, 30, 200, 255]),
        _ => Rgba([120, 120, 120, 255]),
    })
}

fn with(changes: &Changes, picture: &RgbaImage) -> RgbaImage {
    changes.apply(picture, picture)
}

fn mean(picture: &RgbaImage, part: usize) -> f32 {
    picture.pixels().map(|pixel| f32::from(pixel.0[part])).sum::<f32>() / picture.pixels().len() as f32
}

#[test]
fn turning_mirroring_and_cutting_put_things_where_they_belong() {
    let red = |changes: &Changes, x: u32, y: u32| with(changes, &picture()).get_pixel(x, y).0[0] == 200;
    let turned = |quarters| {
        let mut changes = Changes::default();
        changes.turn(quarters);
        changes
    };
    assert_eq!(with(&turned(1), &picture()).dimensions(), (20, 40));
    assert!(red(&turned(1), 18, 2) && !red(&turned(1), 2, 2), "the top left goes to the top right");
    assert!(red(&turned(2), 38, 18) && red(&turned(3), 2, 38));
    let (mut across, mut over) = (Changes::default(), Changes::default());
    across.flip_across();
    over.flip_over();
    assert!(red(&across, 38, 2) && red(&over, 2, 18));
    let cut = Changes { keep: [0.5, 0.0, 1.0, 0.5], ..Changes::default() };
    let done = with(&cut, &picture());
    assert!(done.dimensions() == (20, 10) && done.pixels().all(|pixel| pixel.0[1] == 200));
}

/// Each press does to what is seen what it says, whatever was done before it.
#[test]
fn every_turn_and_mirror_does_what_is_seen() {
    let mut changes = Changes { keep: [0.1, 0.2, 0.8, 0.9], ..Changes::default() };
    type Step = (fn(&mut Changes), fn(&RgbaImage) -> RgbaImage);
    let steps: [Step; 4] = [(|c| c.turn(1), image::imageops::rotate90), (|c| c.flip_across(), image::imageops::flip_horizontal), (|c| c.turn(3), image::imageops::rotate270), (|c| c.flip_over(), image::imageops::flip_vertical)];
    let first = RgbaImage::from_fn(40, 20, |x, y| Rgba([x as u8 * 5, y as u8 * 9, 7, 255]));
    let mut seen = with(&changes, &first);
    for (index, (change, same)) in [0, 1, 0, 3, 2, 1, 0, 0, 3].map(|step: usize| steps[step]).into_iter().enumerate() {
        change(&mut changes);
        seen = same(&seen);
        assert!(with(&changes, &first) == seen, "step {index}: {changes:?}");
    }
}

#[test]
fn a_press_finds_its_place_and_the_place_is_found_again() {
    let changes = Changes { turns: 1, mirror: true, tilt: 73, keep: [0.1, 0.2, 0.7, 0.9], ..Changes::default() };
    for spot in [(0.2, 0.3), (0.5, 0.5), (0.9, 0.6)] {
        let there = changes.pressed(spot.0, spot.1, &picture());
        let back = changes.seen(there, &picture());
        assert!((back.0 - spot.0).abs() < 0.001 && (back.1 - spot.1).abs() < 0.001, "{spot:?} {there:?} {back:?}");
    }
}

#[test]
fn tilting_leaves_no_empty_corners() {
    let plain = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
    for tilt in [-450, -120, 3, 35, 450] {
        let changes = Changes { tilt, ..Changes::default() };
        let done = with(&changes, &plain);
        assert!(done.dimensions() == (60, 40) && done.pixels().all(|pixel| *pixel == Rgba([90, 120, 150, 255])));
        for (x, y) in [(0.0, 0.0), (60.0, 0.0), (0.0, 40.0), (60.0, 40.0)] {
            let (x, y) = changes.back(x, y, 60.0, 40.0);
            assert!((-0.6..=60.6).contains(&x) && (-0.6..=40.6).contains(&y), "{tilt}: {x} {y}");
        }
    }
}

#[test]
fn a_frame_keeps_its_shape_inside_the_picture() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.001;
    for shape in [0.5, 1.0, 1.7] {
        let mut frame = shaped([0.6, 0.1, 1.0, 0.4], shape);
        let fits = |frame: &[f32; 4]| near((frame[2] - frame[0]) / (frame[3] - frame[1]), shape) && frame.iter().all(|side| (-0.001..=1.001).contains(side));
        assert!(fits(&frame), "{frame:?}");
        for (across, down, to) in [(2, 3, (0.6, 0.9)), (0, 1, (0.5, 0.05)), (2, 1, (2.0, -1.0)), (0, 3, (0.99, 0.0))] {
            move_corner(&mut frame, across, down, to, Some(shape));
            assert!(fits(&frame) && frame[2] - frame[0] >= LEAST - 0.001, "{frame:?}");
        }
    }
    let mut frame = [0.2, 0.2, 0.6, 0.6];
    move_frame(&mut frame, (0.9, -0.1));
    assert!(near(frame[0], 0.6) && near(frame[2], 1.0) && near(frame[1], 0.1));
}

#[test]
fn light_and_colour_change_the_right_way() {
    assert_eq!(with(&Changes::default(), &picture()), picture(), "nothing asked for, nothing changed");
    let ramp = RgbaImage::from_fn(256, 8, |x, _| Rgba([(20 + x * 4 / 5) as u8, (15 + x * 4 / 5) as u8, (10 + x * 4 / 5) as u8, 255]));
    let now = |changes: Changes| with(&changes, &ramp);
    for (name, up, down) in [
        ("light", Changes { light: 50, ..Changes::default() }, Changes { light: -50, ..Changes::default() }),
        ("exposure", Changes { exposure: 50, ..Changes::default() }, Changes { exposure: -50, ..Changes::default() }),
        ("bright parts", Changes { bright_parts: 80, ..Changes::default() }, Changes { bright_parts: -80, ..Changes::default() }),
        ("dark parts", Changes { dark_parts: 80, ..Changes::default() }, Changes { dark_parts: -80, ..Changes::default() }),
        ("edges", Changes { edges: -80, ..Changes::default() }, Changes { edges: 80, ..Changes::default() }),
    ] {
        assert!(mean(&now(up), 1) > mean(&ramp, 1) + 2.0 && mean(&now(down), 1) < mean(&ramp, 1) - 2.0, "{name}");
    }
    // Whatever is asked for, a darker point never ends up lighter than a lighter one.
    for value in [-100, 100] {
        for changes in [Changes { bright_parts: value, ..Changes::default() }, Changes { dark_parts: value, ..Changes::default() }, Changes { light: value, exposure: value, ..Changes::default() }] {
            let done = now(changes.clone());
            assert!((1..256).all(|x| done.get_pixel(x, 0).0[1] >= done.get_pixel(x - 1, 0).0[1]), "{changes:?}");
        }
    }
    let dark = now(Changes { dark_parts: 80, ..Changes::default() });
    assert!(dark.get_pixel(40, 0).0[1] > ramp.get_pixel(40, 0).0[1] + 15 && dark.get_pixel(240, 0).0[1].abs_diff(ramp.get_pixel(240, 0).0[1]) < 4);
    assert!(now(Changes { grey: true, ..Changes::default() }).pixels().all(|pixel| pixel.0[0] == pixel.0[2]));
    let warm = now(Changes { warmth: 60, ..Changes::default() }).get_pixel(120, 5).0;
    assert!(warm[0] > ramp.get_pixel(120, 5).0[0] && warm[2] < ramp.get_pixel(120, 5).0[2]);
    let pink = now(Changes { tint: 60, ..Changes::default() }).get_pixel(120, 5).0;
    assert!(pink[1] < ramp.get_pixel(120, 5).0[1] && pink[0] > ramp.get_pixel(120, 5).0[0]);
    let dull = RgbaImage::from_fn(100, 10, |x, _| Rgba([(80 + x / 2) as u8, (70 + x / 2) as u8, (60 + x / 2) as u8, 255]));
    let range = |picture: &RgbaImage| picture.get_pixel(99, 0).0[1] - picture.get_pixel(0, 0).0[1];
    let (some, all) = (with(&Changes { better: 50, ..Changes::default() }, &dull), with(&Changes { better: 100, ..Changes::default() }, &dull));
    assert!(range(&all) > range(&some) && range(&some) > range(&dull));
}

#[test]
fn every_look_differs_and_half_of_one_is_less() {
    let first = RgbaImage::from_fn(64, 48, |x, y| Rgba([(x * 4) as u8, (y * 5) as u8, 90, 255]));
    let apart = |a: &RgbaImage, b: &RgbaImage| a.iter().zip(b.iter()).map(|(a, b)| u32::from(a.abs_diff(*b))).sum::<u32>();
    let done: Vec<RgbaImage> = (0..LOOKS.len()).map(|look| with(&Changes { look, ..Changes::default() }, &first)).collect();
    assert_eq!(done[0], first);
    for (index, one) in done.iter().enumerate() {
        assert!(done[..index].iter().all(|other| apart(one, other) > 5000), "{}", LOOKS[index].name);
        if index > 0 {
            let half = with(&Changes { look: index, look_much: 50, ..Changes::default() }, &first);
            assert!(apart(&half, &first) < apart(one, &first) && apart(&half, &first) > 0);
        }
    }
}

#[test]
fn a_lamp_lights_its_own_place() {
    let first = RgbaImage::from_pixel(200, 100, Rgba([90, 90, 90, 255]));
    let lamp = Lamp { at: (0.25, 0.5), bright: 70, wide: 20, glow: Glow::Gold, on: true };
    let changes = Changes { lamps: vec![lamp], dusk: 50, ..Changes::default() };
    let done = with(&changes, &first);
    let (near, far) = (done.get_pixel(50, 50).0, done.get_pixel(190, 50).0);
    assert!(near[0] > 130 && near[0] > near[2] + 20 && far[0] < 70, "{near:?} {far:?}");
    // It stays with its place when the picture is turned.
    let turned = with(&Changes { turns: 1, ..changes }, &first);
    assert!(turned.get_pixel(50, 50).0[0] > 130 && turned.get_pixel(50, 190).0[0] < 70);
}

#[test]
fn red_eyes_are_mended_and_words_are_written() {
    let mut face = RgbaImage::from_pixel(200, 200, Rgba([210, 170, 150, 255]));
    for y in 98..103 {
        for x in 98..103 {
            face.put_pixel(x, y, Rgba([200, 40, 40, 255]));
        }
    }
    let done = with(&Changes { deep: Deep { eyes: vec![(0.5, 0.5)], ..Deep::default() }, ..Changes::default() }, &face);
    assert!(done.get_pixel(100, 100).0[0] < 60 && *done.get_pixel(95, 100) == Rgba([210, 170, 150, 255]));
    for plain in [false, true] {
        let done = with(&Changes { words: "Summer 1974".into(), words_plain: plain, ..Changes::default() }, &face);
        assert!(done.enumerate_pixels().any(|(_, y, pixel)| y > 170 && pixel.0[..3] == [255, 255, 255]) && done.get_pixel(100, 50) == face.get_pixel(100, 50));
        assert_eq!(done.get_pixel(2, 197) == face.get_pixel(2, 197), plain, "only the band reaches the corner");
    }
}

#[test]
fn lines_are_drawn_where_they_belong_and_can_be_pressed() {
    let first = RgbaImage::from_pixel(300, 200, Rgba([255, 255, 255, 255]));
    let line = |mark: Mark| Line { mark, colour: [200, 0, 0], width: 0.02, spots: vec![(0.2, 0.2), (0.8, 0.7)] };
    let inked = |mark: Mark, x: u32, y: u32| with(&Changes { lines: vec![line(mark)], ..Changes::default() }, &first).get_pixel(x, y).0[1] < 200;
    assert!(inked(Mark::Straight, 150, 90) && inked(Mark::Arrow, 150, 90) && inked(Mark::Marker, 150, 90));
    assert!(!inked(Mark::Ring, 150, 90) && inked(Mark::Ring, 60, 90) && inked(Mark::Box, 60, 42) && !inked(Mark::Ring, 60, 42));
    assert!(line(Mark::Straight).is_at((0.5, 0.45), 1.5) && !line(Mark::Straight).is_at((0.5, 0.7), 1.5) && !line(Mark::Ring).is_at((0.5, 0.45), 1.5));
    // Lines keep to their place on the picture when it is cut.
    let cut = with(&Changes { lines: vec![line(Mark::Straight)], keep: [0.5, 0.0, 1.0, 1.0], ..Changes::default() }, &first);
    assert!(cut.get_pixel(0, 90).0[1] < 200);
    let dot = Line { mark: Mark::Pen, colour: [0, 0, 0], width: 0.1, spots: vec![(0.5, 0.5)] };
    assert!(with(&Changes { lines: vec![dot], ..Changes::default() }, &first).get_pixel(150, 100).0[0] < 10);
}

/// Stripes, with something in the way.
fn stripes(w: u32, h: u32, spoilt: bool) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        if spoilt && (fx - 0.5).hypot((fy - 0.5) * h as f32 / w as f32) < 0.06 {
            return Rgba([230, 40, 200, 255]);
        }
        if (fy * 12.0) as u32 % 2 == 0 { Rgba([60, 110, 60, 255]) } else { Rgba([190, 180, 120, 255]) }
    })
}

#[test]
fn something_rubbed_out_leaves_what_was_around_it() {
    let brush = Brush { spots: vec![(0.47, 0.5), (0.53, 0.5)], width: 0.22 };
    let changes = Changes { deep: Deep { gone: vec![brush], ..Deep::default() }, ..Changes::default() };
    let small = stripes(480, 320, true);
    for (w, h) in [(480, 320), (1440, 960)] {
        let done = changes.apply(&stripes(w, h, true), &small);
        let clean = stripes(w, h, false);
        let wrong = done.pixels().zip(clean.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 60)).count();
        let hole = w as usize * h as usize / 40;
        assert!(wrong * 5 < hole, "{w}: {wrong} of about {hole}");
        assert!(done.get_pixel(5, 5) == clean.get_pixel(5, 5));
        assert_eq!(done, changes.apply(&stripes(w, h, true), &small), "the same every time");
    }
    // All of it at once is more than can be done, and nothing breaks.
    let all = Brush { spots: vec![(0.0, 0.5), (1.0, 0.5)], width: 2.5 };
    let changes = Changes { deep: Deep { gone: vec![all], ..Deep::default() }, ..Changes::default() };
    assert_eq!(changes.apply(&small, &small), small);
}

/// Somebody in a red coat in front of a busy green hedge.
fn somebody(w: u32, h: u32) -> (RgbaImage, impl Fn(f32, f32) -> bool) {
    let inside = |x: f32, y: f32| (x - 0.5).hypot((y - 0.35) * 0.8) < 0.11 || y > 0.48 && (x - 0.5).abs() < 0.12 + (y - 0.48) * 0.25;
    let picture = RgbaImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let busy = (((fx * 90.0).sin() + (fy * 70.0).cos()) * 22.0) as i32;
        let base = if !inside(fx, fy) { [60, 110, 50] } else if fy < 0.48 { [215, 170, 145] } else { [170, 40, 45] };
        Rgba([base[0] + busy, base[1] + busy, base[2] + busy, 255].map(|part: i32| part.clamp(0, 255) as u8))
    });
    (picture, inside)
}

#[test]
fn the_front_is_told_from_what_is_behind() {
    let (small, inside) = somebody(600, 400);
    let (large, _) = somebody(1800, 1200);
    let changes = |how| Changes { deep: Deep { behind: Behind { how, ..Behind::default() }, ..Deep::default() }, ..Changes::default() };
    let away = changes(How::Away).apply(&large, &small);
    let wrong = away.enumerate_pixels().filter(|(x, y, pixel)| (pixel.0[3] > 127) != inside(*x as f32 / 1800.0, *y as f32 / 1200.0)).count();
    assert!(wrong * 100 < 3 * 1800 * 1200, "{wrong}");
    let blue = changes(How::Colour([20, 60, 200])).apply(&small, &small);
    assert!(blue.get_pixel(20, 20).0[2] > 180 && blue.get_pixel(300, 300).0[0] > 120);
    let mut most = changes(How::Blur);
    most.deep.behind.much = 100;
    let blurred = most.apply(&small, &small);
    let rough = |picture: &RgbaImage| (20..120).map(|x| u32::from(picture.get_pixel(x, 60).0[1].abs_diff(picture.get_pixel(x + 1, 60).0[1]))).sum::<u32>();
    assert!(rough(&blurred) * 3 < rough(&small));
    // Brushing over a place puts it on the side that was asked for.
    let brush = |spot| vec![Brush { spots: vec![spot], width: 0.12 }];
    let behind = Behind { how: How::Away, front: brush((0.1, 0.5)), back: brush((0.5, 0.35)), ..Behind::default() };
    let done = Changes { deep: Deep { behind, ..Deep::default() }, ..Changes::default() }.apply(&small, &small);
    assert!(done.get_pixel(60, 200).0[3] > 200 && done.get_pixel(300, 140).0[3] < 60);
}

#[test]
fn a_sloping_picture_is_made_level() {
    let straight = RgbaImage::from_fn(600, 400, |x, y| {
        let wall = x > 350 && x < 500 && y > 90 && y < 250;
        Rgba(if wall { [180, 120, 90, 255] } else if y < 230 { [130, 180, 230, 255] } else { [70, 130, 60, 255] })
    });
    assert!(level(&straight).is_some_and(|tilt| tilt.abs() <= 3), "{:?}", level(&straight));
    for tilt in [-70, -21, 34, 90] {
        let sloping = with(&Changes { tilt, ..Changes::default() }, &straight);
        let found = level(&sloping).unwrap();
        assert!((found + tilt).abs() <= 6, "sloping by {tilt}, and {found} to put it right");
    }
    assert_eq!(level(&RgbaImage::from_pixel(100, 100, Rgba([90, 90, 90, 255]))), None);
}

#[test]
fn a_picture_says_what_it_needs() {
    let ramp = |from: u32, to: u32| RgbaImage::from_fn(200, 50, |x, _| Rgba([(from + x * (to - from) / 200) as u8; 3].map(|v| v).into_iter().chain([255]).collect::<Vec<u8>>().try_into().unwrap()));
    assert_eq!([advice(&ramp(0, 90)), advice(&ramp(170, 255)), advice(&ramp(100, 160)), advice(&ramp(0, 250))], [Advice::Dark, Advice::Bright, Advice::Flat, Advice::Fine]);
}

#[test]
fn sizes_are_what_was_asked_for() {
    let size = |size| Changes { size, ..Changes::default() };
    assert_eq!(size(Size::Email).saved_size(4000, 3000), (1600, 1200));
    assert_eq!(size(Size::Email).saved_size(800, 600), (800, 600), "never made larger");
    let (w, h) = size(Size::FourTimes).saved_size(4000, 3000);
    assert!(w > 4000 && u64::from(w) * u64::from(h) <= 50_100_000, "never more than the computer can hold");
    assert_eq!(size(Size::FourTimes).saved_size(9000, 7000), (9000, 7000));
    assert_eq!(with(&size(Size::Twice), &picture()).dimensions(), (80, 40));
    assert_eq!(with(&size(Size::Half), &picture()).dimensions(), (20, 10));
}

fn jpeg(path: &std::path::Path, exif: &[exif::Field], meant: &[u8]) {
    use image::ImageEncoder;
    let mut writer = exif::experimental::Writer::new();
    exif.iter().for_each(|field| writer.push_field(field));
    let mut bytes = std::io::Cursor::new(Vec::new());
    writer.write(&mut bytes, false).unwrap();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(std::fs::File::create(path).unwrap(), 95);
    encoder.set_exif_metadata(bytes.into_inner()).unwrap();
    encoder.set_icc_profile(meant.to_vec()).unwrap();
    DynamicImage::ImageRgba8(picture()).into_rgb8().write_with_encoder(encoder).unwrap();
}

#[test]
fn the_day_and_the_colours_go_along_but_not_the_place() {
    use exif::{Field, In, Tag, Value};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Garden.jpg");
    let words = |tag, text: &str| Field { tag, ifd_num: In::PRIMARY, value: Value::Ascii(vec![text.into()]) };
    let degrees = [51, 30, 0].map(|num| exif::Rational { num, denom: 1 }).to_vec();
    let mut meant = vec![0u8; 128];
    meant[16..20].copy_from_slice(b"RGB ");
    jpeg(&path, &[words(Tag::Make, "Canon"), words(Tag::Model, "Canon Pretend"), words(Tag::DateTimeOriginal, "2009:07:04 15:30:00"), Field { tag: Tag::Orientation, ifd_num: In::PRIMARY, value: Value::Short(vec![6]) }, Field { tag: Tag::GPSLatitude, ifd_num: In::PRIMARY, value: Value::Rational(degrees) }], &meant);
    let first = facts(&path).unwrap();
    assert_eq!((first.wide, first.high, first.camera.as_deref(), first.has_place), (20, 40, Some("Canon Pretend"), true));
    let small = read(&path, 1000).unwrap();
    for sort in [Sort::Jpg, Sort::Png] {
        let changes = Changes { light: 20, sort, ..Changes::default() };
        let saved = save(&path, &changes, &small).unwrap();
        let about = keep::facts(&saved).unwrap();
        assert_eq!((about.wide, about.high, about.camera.as_deref(), about.has_place), (20, 40, Some("Canon Pretend"), false), "the right way up, once");
        let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(std::fs::File::open(&saved).unwrap())).unwrap();
        assert!(exif.get_field(Tag::DateTimeOriginal, In::PRIMARY).unwrap().display_value().to_string().starts_with("2009-07-04"));
        let mut decoder = image::ImageReader::open(&saved).unwrap().into_decoder().unwrap();
        assert_eq!(image::ImageDecoder::icc_profile(&mut decoder).unwrap().as_deref(), Some(&meant[..]));
    }
}

#[test]
fn the_original_is_never_written_over() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Garden.jpg");
    DynamicImage::ImageRgba8(picture()).into_rgb8().save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let small = picture();
    let first = save(&path, &Changes { turns: 1, ..Changes::default() }, &small).unwrap();
    let second = save(&first, &Changes { grey: true, ..Changes::default() }, &small).unwrap();
    assert_eq!((first.file_name().unwrap(), second.file_name().unwrap()), ("Garden (changed).jpg".as_ref(), "Garden (changed 2).jpg".as_ref()));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(image::open(&second).unwrap().into_rgb8().dimensions(), (20, 40));
    // See-through parts need the other kind of file.
    let away = Changes { deep: Deep { behind: Behind { how: How::Away, ..Behind::default() }, ..Deep::default() }, ..Changes::default() };
    assert!(save(&path, &away, &small).unwrap().extension().is_some_and(|ending| ending == "png"));
    let white = save(&path, &Changes { sort: Sort::Jpg, ..away }, &small).unwrap();
    assert!(white.extension().is_some_and(|ending| ending == "jpg"));
}
