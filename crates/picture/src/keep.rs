//! Reading a picture, what is written in it, and saving the changed one.

use crate::{Changes, How, Sort};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits, RgbaImage};
use std::{
    io::{BufRead, Cursor, Seek},
    path::{Path, PathBuf},
};

fn open(path: &Path) -> Option<impl ImageDecoder> {
    ready(ImageReader::open(path).ok()?)
}

fn ready<R: BufRead + Seek + 'static>(reader: ImageReader<R>) -> Option<impl ImageDecoder> {
    let mut reader = reader.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(1024 * 1024 * 1024);
    reader.limits(limits);
    reader.into_decoder().ok()
}

/// The right way up, and no larger than this.
pub fn read(path: &Path, size: u32) -> Option<RgbaImage> {
    whole(open(path)?, size)
}

/// The same, for one that is not in a file here, such as a camera's small copy.
pub fn read_bytes(bytes: Vec<u8>, size: u32) -> Option<RgbaImage> {
    whole(ready(ImageReader::new(Cursor::new(bytes)))?, size)
}

fn whole(mut decoder: impl ImageDecoder, size: u32) -> Option<RgbaImage> {
    let turned = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if image.width() > size || image.height() > size {
        image = image.thumbnail(size, size);
    }
    image.apply_orientation(turned);
    Some(image.into_rgba8())
}

/// What a camera wrote about a picture, in words.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Facts {
    pub wide: u32,
    pub high: u32,
    pub bytes: u64,
    pub camera: Option<String>,
    /// Such as "1/200 s, f/2.8, ISO 100".
    pub shot: Option<String>,
    pub has_place: bool,
}

fn written(path: &Path) -> Option<exif::Exif> {
    let file = std::fs::File::open(path).ok()?;
    exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()
}

pub fn facts(path: &Path) -> Option<Facts> {
    use exif::{In, Tag};
    let mut decoder = open(path)?;
    let (mut wide, mut high) = decoder.dimensions();
    if decoder.orientation().is_ok_and(|turned| {
        use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
        matches!(turned, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)
    }) {
        (wide, high) = (high, wide);
    }
    let bytes = std::fs::metadata(path).map_or(0, |about| about.len());
    let mut facts = Facts { wide, high, bytes, ..Facts::default() };
    if let Some(exif) = written(path) {
        let words = |tag: Tag| {
            let field = exif.get_field(tag, In::PRIMARY)?;
            let exif::Value::Ascii(said) = &field.value else { return None };
            let text = String::from_utf8_lossy(said.first()?).trim_matches(['\0', ' ']).to_owned();
            Some(text).filter(|text| !text.is_empty())
        };
        facts.camera = match (words(Tag::Make), words(Tag::Model)) {
            (Some(make), Some(model)) if !model.to_lowercase().starts_with(&make.to_lowercase()) => Some(format!("{make} {model}")),
            (_, Some(model)) => Some(model),
            (make, None) => make,
        };
        let shown = |tag: Tag| exif.get_field(tag, In::PRIMARY).map(|field| field.display_value().to_string());
        let shot: Vec<String> = [shown(Tag::ExposureTime).map(|time| format!("{time} s")), shown(Tag::FNumber).map(|stop| format!("f/{stop}")), shown(Tag::PhotographicSensitivity).map(|speed| format!("ISO {speed}"))].into_iter().flatten().collect();
        facts.shot = (!shot.is_empty()).then(|| shot.join(", "));
        facts.has_place = exif.get_field(Tag::GPSLatitude, In::PRIMARY).is_some();
    }
    Some(facts)
}

/// The day it was taken and the camera go along. The place does not, because
/// changed pictures are often sent to others, and neither does the camera's own
/// small copy, which would still show what was cut off or rubbed out.
fn goes_along(path: &Path) -> Option<Vec<u8>> {
    use exif::{In, Tag, experimental::Writer};
    let exif = written(path)?;
    let fields: Vec<&exif::Field> = [Tag::Make, Tag::Model, Tag::DateTime, Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::OffsetTimeOriginal].into_iter().filter_map(|tag| exif.get_field(tag, In::PRIMARY)).collect();
    if fields.is_empty() {
        return None;
    }
    let mut writer = Writer::new();
    fields.iter().for_each(|field| writer.push_field(field));
    let mut bytes = std::io::Cursor::new(Vec::new());
    writer.write(&mut bytes, true).ok()?;
    Some(bytes.into_inner())
}

/// Pictures with see-through parts and drawings stay exact.
fn ending(from: &Path, changes: &Changes) -> &'static str {
    let was_png = from.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("png"));
    match changes.sort {
        Sort::Jpg => "jpg",
        Sort::Png => "png",
        Sort::Same if was_png || changes.deep.behind.how == How::Away => "png",
        Sort::Same => "jpg",
    }
}

/// "Garden.jpg" is saved as "Garden (changed).jpg", or "(changed 2)" after that.
pub fn new_name(path: &Path, changes: &Changes) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = name.split(" (changed").next().unwrap_or(&name).to_owned();
    let ending = ending(path, changes);
    let folder = path.parent().unwrap_or(Path::new("."));
    (1..).map(|count| folder.join(if count == 1 { format!("{name} (changed).{ending}") } else { format!("{name} (changed {count}).{ending}") })).find(|path| !path.exists()).unwrap_or_default()
}

/// `small` is the copy that was shown while choosing.
pub fn save(from: &Path, changes: &Changes, small: &RgbaImage) -> Option<PathBuf> {
    let picture = read(from, u32::MAX)?;
    // How the colours are meant. Those for printing or for greys do not fit here.
    let meant = open(from)?.icc_profile().ok().flatten().filter(|profile| profile.get(16..20) == Some(b"RGB "));
    let done = changes.apply(&picture, small);
    drop(picture);
    let path = new_name(from, changes);
    let about = goes_along(from);
    let write = || -> image::ImageResult<()> {
        let mut file = std::io::BufWriter::new(std::fs::File::create_new(&path)?);
        if path.extension().is_some_and(|ending| ending == "png") {
            let mut encoder = image::codecs::png::PngEncoder::new(&mut file);
            // The picture itself matters more than what is written about it.
            let _ = meant.map(|meant| encoder.set_icc_profile(meant));
            let _ = about.map(|about| encoder.set_exif_metadata(about));
            DynamicImage::ImageRgba8(done).write_with_encoder(encoder)?;
        } else {
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, if changes.light_file { 75 } else { 93 });
            let _ = meant.map(|meant| encoder.set_icc_profile(meant));
            let _ = about.map(|about| encoder.set_exif_metadata(about));
            DynamicImage::ImageRgba8(on_white(done)).into_rgb8().write_with_encoder(encoder)?;
        }
        std::io::Write::flush(&mut file)?;
        Ok(())
    };
    if path.exists() {
        return None;
    }
    if write().is_err() {
        // Half a picture is worse than none.
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(path)
}

/// This kind of file has no see-through parts.
fn on_white(mut picture: RgbaImage) -> RgbaImage {
    for pixel in picture.pixels_mut().filter(|pixel| pixel.0[3] < 255) {
        let much = f32::from(pixel.0[3]) / 255.0;
        for part in 0..3 {
            pixel.0[part] = (255.0 + (f32::from(pixel.0[part]) - 255.0) * much).round() as u8;
        }
        pixel.0[3] = 255;
    }
    picture
}
