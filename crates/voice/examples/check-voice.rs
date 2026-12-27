//! Says one sentence into a WAV file, then has the listening part write it down again,
//! so that both can be checked on a computer with no microphone:
//! `cargo run --release -p companion_voice --example check-voice -- FOLDER [--aloud]`
//! FOLDER holds the voice files. The WAV file is put there too.

fn main() {
    #[cfg(any(target_os = "linux", windows))]
    check();
}

#[cfg(any(target_os = "linux", windows))]
fn check() {
    use companion_voice::{Speech, download};
    use std::time::{Duration, Instant};

    const SENTENCE: &str = "Please remind me to water the garden tomorrow morning.";
    const HERTZ: u32 = 48_000;

    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("give the folder holding the voice files"));
    let speech = Speech::new(folder.clone());
    if !speech.is_ready() {
        return println!("not ready: {} megabytes still to fetch, possible: {}", download::megabytes(&folder), speech.is_possible());
    }
    let started = Instant::now();
    let sound = speech.render(SENTENCE, "Emma", 0, HERTZ).expect("the voice files are damaged");
    println!("said \"{SENTENCE}\" as {:.1} seconds of sound in {:?}", sound.len() as f32 / HERTZ as f32, started.elapsed());
    let file = folder.join("check.wav");
    save(&file, &sound, HERTZ).expect("the WAV file could not be written");

    if std::env::args().any(|argument| argument == "--aloud") {
        let started = Instant::now();
        speech.say(SENTENCE, "Emma", 0);
        while speech.is_speaking() && speech.level() == 0.0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("first sound from the loudspeakers after {:?}", started.elapsed());
        while speech.is_speaking() && started.elapsed() < Duration::from_secs(40) {
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("{} after {:?}", if speech.is_speaking() { "STILL SPEAKING" } else { "finished speaking" }, started.elapsed());
    }

    let (sound, hertz) = read(&file).expect("the WAV file could not be read");
    let started = Instant::now();
    let heard = speech.write_down(&sound, hertz).expect("the listening files are damaged");
    println!("heard \"{}\" in {:?}", heard.join(" "), started.elapsed());
}

/// Sixteen-bit mono, which everything can play.
#[cfg(any(target_os = "linux", windows))]
fn save(file: &std::path::Path, sound: &[f32], hertz: u32) -> std::io::Result<()> {
    let bytes = sound.len() as u32 * 2;
    let mut all = Vec::from(*b"RIFF");
    all.extend((36 + bytes).to_le_bytes());
    all.extend(b"WAVEfmt ");
    all.extend([16, 0, 0, 0, 1, 0, 1, 0]);
    all.extend(hertz.to_le_bytes());
    all.extend((hertz * 2).to_le_bytes());
    all.extend([2, 0, 16, 0]);
    all.extend(b"data");
    all.extend(bytes.to_le_bytes());
    all.extend(sound.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    std::fs::write(file, all)
}

/// Reads back what `save` wrote.
#[cfg(any(target_os = "linux", windows))]
fn read(file: &std::path::Path) -> Option<(Vec<f32>, u32)> {
    let all = std::fs::read(file).ok()?;
    let hertz = u32::from_le_bytes(all.get(24..28)?.try_into().ok()?);
    let sound = all.get(44..)?.as_chunks().0.iter().map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0).collect();
    Some((sound, hertz))
}
