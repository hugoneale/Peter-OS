//! What the screen and the player say to each other, and what is remembered
//! about music and films between one day and the next.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// What the player is asked to do, one line of JSON each.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Command {
    /// Starts at this many seconds, with words from a file beside it if there is one.
    Open { path: PathBuf, at: f64, words: Option<PathBuf> },
    Play,
    Pause,
    Go(f64),
    /// 1 is as it was made.
    Speed(f64),
    /// 1 is as it was made, and more makes a quiet film louder.
    Loud(f64),
    /// Voices brought forward, and rumbling and sudden bangs held back.
    Clear(bool),
    /// 0 is as it was made.
    Bright(f64),
    /// Which of the film's own words are wanted, if any.
    Words(Option<usize>),
    /// Which of its sounds, such as another language or one that describes the picture.
    Sound(usize),
    /// The largest picture that is of use, in real pixels.
    Room(u32, u32),
    /// The last picture has been taken, so the next may be put there.
    Taken,
    Close,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Event {
    Opened { length: f64, film: bool, sounds: Vec<String>, words: Vec<String> },
    /// What the file says about itself. The cover, if any, is beside the picture.
    About { title: String, by: String, album: String, cover: bool },
    /// Why it can't be played, in words for the user.
    Failed(String),
    /// It plays, without this.
    Missing(String),
    Frame { width: u32, height: u32 },
    At { seconds: f64, playing: bool },
    /// Words to show until this many seconds.
    Say { text: String, until: f64 },
    End,
}

/// Everything that is kept about playing.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Kept {
    /// Where each long one was left: seconds, how long it is, and the day.
    pub left: HashMap<PathBuf, Left>,
    /// From 0 to 150.
    pub loud: u16,
    pub clear: bool,
    /// In hundredths.
    pub speed: u16,
    pub words: bool,
    /// In hundredths of the ordinary size.
    pub words_size: u16,
    /// In hundredths, from 0 upwards.
    pub bright: u8,
    pub again: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Left {
    pub at: f64,
    pub length: f64,
    pub when: i64,
}

impl Default for Kept {
    fn default() -> Self {
        Self { left: HashMap::new(), loud: 100, clear: false, speed: 100, words: true, words_size: 100, bright: 0, again: false }
    }
}

/// How many places are remembered.
const MOST: usize = 200;

impl Kept {
    /// Remembers a place, unless it has hardly begun or is as good as over. A
    /// song is short, and always starts from its beginning.
    pub fn leave(&mut self, path: &Path, at: f64, length: f64, when: i64) {
        let ending = (length * 0.03).clamp(15.0, 180.0);
        if is_on_disc(path) && !is_disc_film(path) || length < 600.0 || at < 30.0 || at > length - ending {
            self.left.remove(path);
            return;
        }
        self.left.insert(path.into(), Left { at, length, when });
        while self.left.len() > MOST {
            let Some(oldest) = self.left.iter().min_by_key(|(_, left)| left.when).map(|(path, _)| path.clone()) else { break };
            self.left.remove(&oldest);
        }
    }

    /// Where to go on from: a few seconds earlier, to pick up the story again.
    pub fn from(&self, path: &Path) -> f64 {
        self.left.get(path).map_or(0.0, |left| (left.at - 8.0).max(0.0))
    }

    /// The ones that were left part of the way through, the latest first.
    pub fn unfinished(&self) -> Vec<(&PathBuf, &Left)> {
        let mut all: Vec<_> = self.left.iter().filter(|(path, _)| path.exists()).collect();
        all.sort_by_key(|(_, left)| std::cmp::Reverse(left.when));
        all
    }
}

/// Whether this is a film on a disc that was made for a television player. Its
/// name says which disc it is on, so its place can be remembered.
pub fn is_disc_film(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == "dvd")
}

/// Whether this is a song or a film on a disc, for which there is no real file. The
/// next music disc uses the same names, so nothing is remembered about songs.
pub fn is_on_disc(path: &Path) -> bool {
    let folder = path.parent().and_then(Path::file_name).and_then(|name| name.to_str()).unwrap_or_default();
    path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("cda")) || is_disc_film(path) || folder.starts_with("cdda:")
}

/// Such as "1:02:09", or "3:05" for something shorter than an hour.
pub fn clock(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The same to be read out, such as "1 hour 2 minutes".
pub fn said(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let part = |count: u64, one: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") };
    match (all / 3600, all / 60 % 60) {
        (0, 0) => part(all, "second"),
        (0, minutes) => part(minutes, "minute"),
        (hours, 0) => part(hours, "hour"),
        (hours, minutes) => format!("{} {}", part(hours, "hour"), part(minutes, "minute")),
    }
}

/// Words for a film that are in a file beside it with the same name.
pub fn words_beside(film: &Path) -> Option<PathBuf> {
    let stem = film.file_stem()?.to_str()?;
    let mut found: Vec<PathBuf> = std::fs::read_dir(film.parent()?)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let ending = path.extension().and_then(|ending| ending.to_str()).map(str::to_ascii_lowercase);
            let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
            // "Film.srt", and "Film.en.srt" for one of several languages.
            matches!(ending.as_deref(), Some("srt" | "vtt")) && (name == stem || name.strip_prefix(stem).is_some_and(|rest| rest.starts_with('.')))
        })
        .collect();
    found.sort_by_key(|path| {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        (!(name.ends_with(".en") || name.ends_with(".eng") || name == stem.to_lowercase()), name)
    });
    found.into_iter().next()
}

/// Something said in a film, and when.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub from: f64,
    pub until: f64,
    pub text: String,
}

/// Reads the words of a film from an ".srt" or ".vtt" file, in order.
pub fn lines(file: &[u8]) -> Vec<Line> {
    // Older ones are often not in today's alphabet.
    let text = match (file, std::str::from_utf8(file)) {
        ([0xff, 0xfe, rest @ ..], _) => String::from_utf16_lossy(&rest.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>()),
        (_, Ok(text)) => text.to_owned(),
        _ => file.iter().map(|byte| if *byte == 0x92 { '’' } else { *byte as char }).collect(),
    };
    let time = |text: &str| {
        let mut parts = text.trim().split_whitespace().next()?.rsplit(':');
        let seconds: f64 = parts.next()?.replace(',', ".").parse().ok()?;
        let minutes: f64 = parts.next()?.parse().ok()?;
        let hours: f64 = parts.next().map_or(Some(0.0), |hours| hours.parse().ok())?;
        Some(hours * 3600.0 + minutes * 60.0 + seconds)
    };
    let mut lines: Vec<Line> = Vec::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for block in text.split("\n\n") {
        let mut rows = block.lines().skip_while(|row| !row.contains("-->"));
        let Some((from, until)) = rows.next().and_then(|row| row.split_once("-->")).and_then(|(from, until)| Some((time(from)?, time(until)?))) else { continue };
        let text = plain(&rows.collect::<Vec<_>>().join("\n")).trim().to_owned();
        if !text.is_empty() && until > from {
            lines.push(Line { from, until, text });
        }
    }
    lines.sort_by(|a, b| a.from.total_cmp(&b.from));
    lines
}

/// Takes slanting and colours out, and leaves the words.
pub fn plain(marked: &str) -> String {
    let mut words = String::with_capacity(marked.len());
    let mut rest = marked;
    while let Some(at) = rest.find('<') {
        words.push_str(&rest[..at]);
        // A sign that nothing closes is only a sign.
        match rest[at..].find('>') {
            Some(end) => rest = &rest[at + end + 1..],
            None => {
                words.push_str(&rest[at..]);
                rest = "";
            }
        }
    }
    words.push_str(rest);
    [("&lt;", "<"), ("&gt;", ">"), ("&apos;", "'"), ("&#39;", "'"), ("&quot;", "\""), ("&nbsp;", " "), ("&amp;", "&")].into_iter().fold(words, |words, (code, letter)| words.replace(code, letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_remembered_about_songs_on_a_disc() {
        let mut kept = Kept::default();
        for path in ["D:/Track01.cda", "/run/user/1000/gvfs/cdda:host=sr0/Track 1.wav"] {
            assert!(is_on_disc(Path::new(path)));
            kept.leave(Path::new(path), 900.0, 2_400.0, 1);
        }
        assert!(kept.left.is_empty() && !is_on_disc(Path::new("/home/ann/Music/Track 1.wav")));
        let film = Path::new("D:/VIDEO_TS/Film 1 (0a1b2c3d).dvd");
        kept.leave(film, 900.0, 2_400.0, 1);
        assert!(is_on_disc(film) && kept.from(film) > 800.0, "a film goes on from where it was");
    }

    #[test]
    fn a_film_goes_on_from_where_it_was_left() {
        let (film, song) = (Path::new("/films/The garden.mp4"), Path::new("/music/Song.mp3"));
        let mut kept = Kept::default();
        kept.leave(film, 1500.0, 5400.0, 1);
        kept.leave(song, 100.0, 200.0, 1);
        assert_eq!((kept.from(film), kept.from(song)), (1492.0, 0.0));
        kept.leave(film, 5350.0, 5400.0, 2);
        assert_eq!(kept.from(film), 0.0, "it has been seen");
        for count in 0..250 {
            kept.leave(&PathBuf::from(format!("/films/{count}.mp4")), 900.0, 5400.0, count);
        }
        assert!(kept.left.len() == MOST && kept.left.contains_key(Path::new("/films/249.mp4")));
    }

    #[test]
    fn times_can_be_read_and_said() {
        assert_eq!((clock(185.4), clock(3729.0)), ("3:05".into(), "1:02:09".into()));
        assert_eq!((said(61.0), said(3720.0), said(5.0)), ("1 minute".into(), "1 hour 2 minutes".into(), "5 seconds".into()));
    }

    #[test]
    fn words_in_english_are_found_beside_a_film() {
        let folder = tempfile::tempdir().unwrap();
        let film = folder.path().join("Garden.mkv");
        for name in ["Garden.fr.srt", "Garden.en.srt", "Gardener.srt", "Garden.txt"] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        assert_eq!(words_beside(&film), Some(folder.path().join("Garden.en.srt")));
    }

    #[test]
    fn words_are_read_from_their_file() {
        let file = "WEBVTT\n\n1\r\n00:00:01,000 --> 00:00:03,500\r\n<i>Good morning</i> &amp; welcome,\r\nboth of you.\r\n\r\nNOTE nothing\r\n\r\n01:02.000 --> 01:04.000 line:80%\r\n2 < 3\r\n";
        let found = lines(file.as_bytes());
        assert_eq!(found[0], Line { from: 1.0, until: 3.5, text: "Good morning & welcome,\nboth of you.".into() });
        assert_eq!((found.len(), found[1].from, found[1].text.as_str()), (2, 62.0, "2 < 3"));
        assert_eq!(lines(b"1\n00:00:01,000 --> 00:00:02,000\nCaf\xe9, isn\x92t it\n")[0].text, "Café, isn’t it");
    }
}
