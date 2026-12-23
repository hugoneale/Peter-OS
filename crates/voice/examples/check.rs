//! Tries the realistic voice and the microphone without the rest of the program:
//! `cargo run --release -p companion_voice --example check -- FOLDER`
//! Fetches the voice files into FOLDER if they are missing, speaks one sentence,
//! then writes down what it hears for a minute.

use companion_voice::{Heard, Speech, download::Download};
use std::time::{Duration, Instant};

fn main() {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("give a folder for the voice files"));
    let mut speech = Speech::new(folder.clone());
    if !speech.is_ready() {
        let download = Download::start(folder, || {});
        let result = loop {
            if let Some(result) = download.finished() {
                break result;
            }
            println!("{:.0}%", download.progress() * 100.0);
            std::thread::sleep(Duration::from_secs(2));
        };
        println!("download: {result:?}");
    }
    let started = Instant::now();
    speech.say("Hello. You spent £42.50 at Tesco on 14/03/2027. What can I do for you?", "Emma", -2);
    while speech.is_speaking() && speech.level() == 0.0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("first sound after {:?}", started.elapsed());
    while speech.is_speaking() {
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("finished speaking after {:?}", started.elapsed());
    speech.listen(|| {});
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(60) {
        match speech.heard() {
            Some(Heard::Trouble(why)) => return println!("{why}"),
            Some(heard) => println!("{:?} {heard:?}", started.elapsed()),
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}
