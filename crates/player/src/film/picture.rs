//! Makes a picture from a disc ready for the screen.

use filmcraft_mpeg2v::Picture;

/// The largest size of the film's own shape that fits in the room, without making it larger.
pub fn fit((wide, high): (u32, u32), (across, down): (u32, u32), room: (u32, u32)) -> Option<(u32, u32)> {
    if wide == 0 || high == 0 {
        return None;
    }
    // The dots of some films, such as those from discs, are not square.
    let shape = if across > 0 && down > 0 { f64::from(across) / f64::from(down) } else { f64::from(wide) / f64::from(high) };
    let (wide, high) = (f64::from(high) * shape, f64::from(high));
    let scale = (f64::from(room.0) / wide).min(f64::from(room.1) / high).min(1.0);
    Some(((wide * scale).round().max(1.0) as u32, (high * scale).round().max(1.0) as u32))
}

/// Two halves of these pictures were taken one after the other, so what moves has
/// a comb at its edges. There, the lines between are made from those beside them.
fn combed(luma: &[u8], width: usize) -> Vec<u8> {
    let mut out = luma.to_vec();
    let lines = luma.len() / width;
    for line in (1..lines.saturating_sub(1)).step_by(2) {
        let row = |line: usize| &luma[line * width..][..width];
        for (((above, here), below), out) in row(line - 1).iter().zip(row(line)).zip(row(line + 1)).zip(&mut out[line * width..][..width]) {
            let (a, h, b) = (i32::from(*above), i32::from(*here), i32::from(*below));
            if (h - a) * (h - b) > 80 {
                *out = ((a + b + 1) / 2) as u8;
            }
        }
    }
    out
}

/// For each dot across or down: the two it lies between, and how near it is to the second.
fn between(from: usize, to: usize) -> Vec<(usize, usize, u32)> {
    (0..to)
        .map(|at| {
            let place = ((at as f32 + 0.5) * from as f32 / to as f32 - 0.5).clamp(0.0, (from - 1) as f32);
            let first = place as usize;
            (first, (first + 1).min(from - 1), ((place - first as f32) * 256.0) as u32)
        })
        .collect()
}

/// Its width, its height, and its colours as red, green, blue and nothing.
pub fn shown(picture: &Picture, room: (u32, u32), bright: f32) -> (u32, u32, Vec<u8>) {
    let shape = picture.info.dar.unwrap_or((4, 3));
    let (wide, high) = (picture.width as usize, picture.height as usize);
    let (width, height) = fit((picture.width, picture.height), shape, room).unwrap_or((picture.width, picture.height));
    let mended = (!picture.progressive_frame).then(|| combed(&picture.y, wide));
    let luma = mended.as_deref().unwrap_or(&picture.y);
    let (half, half_high) = (picture.chroma_width() as usize, picture.chroma_height() as usize);
    let (across, down) = (between(wide, width as usize), between(high, height as usize));
    let brighter: [u8; 256] = std::array::from_fn(|part| (part as f32 * (1.0 + bright * 0.3) + bright * 0.25 * 255.0).min(255.0) as u8);
    let mut pixels = vec![255; width as usize * height as usize * 4];
    let mut line = vec![0i32; width as usize];
    for (row, (top, bottom, low)) in pixels.chunks_exact_mut(width as usize * 4).zip(&down) {
        let (above, below) = (&luma[top * wide..][..wide], &luma[bottom * wide..][..wide]);
        for (out, (left, right, near)) in line.iter_mut().zip(&across) {
            let mix = |line: &[u8]| u32::from(line[*left]) * (256 - near) + u32::from(line[*right]) * near;
            *out = ((mix(above) * (256 - low) + mix(below) * low) >> 16) as i32;
        }
        let colour = (top * half_high / high) * half;
        let (blue, red) = (&picture.cb[colour..][..half], &picture.cr[colour..][..half]);
        for ((dot, light), (left, ..)) in row.as_chunks_mut::<4>().0.iter_mut().zip(&line).zip(&across) {
            let place = left * half / wide;
            let (y, u, v) = ((light - 16) * 298 + 128, i32::from(blue[place]) - 128, i32::from(red[place]) - 128);
            let part = |sum: i32| brighter[(sum >> 8).clamp(0, 255) as usize];
            *dot = [part(y + 409 * v), part(y - 100 * u - 208 * v), part(y + 516 * u), 255];
        }
    }
    (width, height, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape() {
        assert_eq!(fit((640, 360), (16, 9), (320, 200)), Some((320, 180)));
        assert_eq!(fit((720, 576), (16, 9), (1920, 1080)), Some((1024, 576)), "a disc's dots are wide");
        assert_eq!(fit((640, 360), (0, 0), (1920, 1080)), Some((640, 360)), "never larger");
        assert_eq!(fit((0, 0), (0, 0), (100, 100)), None);
    }

    #[test]
    fn a_comb_is_taken_out_and_edges_are_left() {
        let comb: Vec<u8> = (0..6).flat_map(|line| [if line % 2 == 0 { 20 } else { 200 }; 4]).collect();
        assert!(combed(&comb, 4)[..20].iter().all(|dot| *dot == 20));
        let edge: Vec<u8> = (0..6).flat_map(|line| [if line < 3 { 20 } else { 200 }; 4]).collect();
        assert_eq!(combed(&edge, 4), edge);
    }
}
