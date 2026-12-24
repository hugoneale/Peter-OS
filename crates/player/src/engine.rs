use companion_core::player::{Command, Event, Line, lines, plain};
use gst::prelude::*;
use std::{
    fs::File,
    io::{BufRead, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{RecvTimeoutError, channel},
    },
    time::Duration,
};

/// GStreamer's own names for what `playbin` should do.
const PICTURE_SOUND_WORDS: &str = "video+audio+text+soft-volume+deinterlace";
const PICTURE_SOUND: &str = "video+audio+soft-volume+deinterlace";
/// Larger covers are not worth the wait.
const LARGEST_COVER: usize = 8_000_000;

fn say(event: &Event) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(event).unwrap_or_default();
    // The screen has gone if nobody is reading this.
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

/// The picture that is shown, and the next one.
struct Canvas {
    file: File,
    /// The screen is still looking at the last one.
    busy: bool,
    next: Option<gst::Sample>,
}

impl Canvas {
    fn paint(&mut self) {
        if self.busy {
            return;
        }
        let Some(sample) = self.next.take() else { return };
        let (Some(buffer), Some(info)) = (sample.buffer(), sample.caps().and_then(|caps| gst_video::VideoInfo::from_caps(caps).ok())) else { return };
        let Ok(frame) = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info) else { return };
        let (Ok(pixels), line) = (frame.plane_data(0), info.width() as usize * 4) else { return };
        let stride = info.stride()[0] as usize;
        let written = if stride == line {
            self.file.write_all_at(&pixels[..line * info.height() as usize], 0)
        } else {
            (0..info.height() as usize).try_for_each(|row| self.file.write_all_at(&pixels[row * stride..][..line], (row * line) as u64))
        };
        if written.is_ok() {
            self.busy = true;
            say(&Event::Frame { width: info.width(), height: info.height() });
        }
    }
}

struct Player {
    bin: gst::Element,
    folder: PathBuf,
    canvas: Arc<Mutex<Canvas>>,
    size: gst::Element,
    balance: gst::Element,
    equal: gst::Element,
    squeeze: gst::Element,
    gain: gst::Element,
    speed: f64,
    /// Where to begin, until it has.
    begin: Option<f64>,
    playing: bool,
    open: bool,
    about: Event,
    /// Words from a file beside the film, and whether they are wanted.
    beside: Vec<Line>,
    wanted: bool,
    saying: Option<usize>,
}

/// `name` with its settings, or why it is not there.
fn part(name: &str, settings: &[(&str, &str)]) -> Result<gst::Element, gst::glib::BoolError> {
    let part = gst::ElementFactory::make(name).build()?;
    for (key, value) in settings {
        part.set_property_from_str(key, value);
    }
    Ok(part)
}

/// Parts that are always there, one after another, as one part.
fn chain(parts: &[&gst::Element]) -> Result<gst::Bin, gst::glib::BoolError> {
    let bin = gst::Bin::new();
    bin.add_many(parts)?;
    gst::Element::link_many(parts)?;
    for (part, side) in [(parts.first(), "sink"), (parts.last(), "src")] {
        let pad = part.and_then(|part| part.static_pad(side)).ok_or_else(|| gst::glib::bool_error!("no pad"))?;
        bin.add_pad(&gst::GhostPad::with_target(&pad)?)?;
    }
    Ok(bin)
}

fn room(width: u32, height: u32) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", "RGBA")
        .field("width", gst::IntRange::new(1, width.clamp(160, 1920) as i32))
        .field("height", gst::IntRange::new(1, height.clamp(120, 1080) as i32))
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .build()
}

impl Player {
    fn new(folder: PathBuf, silent: bool) -> Result<Self, Box<dyn std::error::Error>> {
        let file = File::options().write(true).create(true).truncate(true).open(folder.join("picture"))?;
        let canvas = Arc::new(Mutex::new(Canvas { file, busy: false, next: None }));

        let show = |canvas: &Arc<Mutex<Canvas>>, sample: Option<gst::Sample>| {
            if let (Ok(mut canvas), Some(sample)) = (canvas.lock(), sample) {
                canvas.next = Some(sample);
                canvas.paint();
            }
            Ok(gst::FlowSuccess::Ok)
        };
        let (first, later) = (canvas.clone(), canvas.clone());
        let pictures = gst_app::AppSink::builder()
            .max_buffers(1)
            .drop(true)
            .callbacks(gst_app::AppSinkCallbacks::builder().new_preroll(move |sink| show(&first, sink.pull_preroll().ok())).new_sample(move |sink| show(&later, sink.pull_sample().ok())).build())
            .build();
        // Telephones say which way up they were held, and this turns the film.
        let turn = part("videoflip", &[("video-direction", "auto")])?;
        let balance = part("videobalance", &[])?;
        let (convert, scale) = (part("videoconvert", &[])?, part("videoscale", &[("add-borders", "false")])?);
        let size = part("capsfilter", &[])?;
        size.set_property("caps", room(1280, 720));
        let screen = chain(&[&part("videoconvert", &[])?, &turn, &balance, &convert, &scale, &size])?;
        let whole = gst::Bin::new();
        whole.add_many([screen.upcast_ref::<gst::Element>(), pictures.upcast_ref()])?;
        screen.link(&pictures)?;
        let pad = screen.static_pad("sink").ok_or("no pad")?;
        whole.add_pad(&gst::GhostPad::with_target(&pad)?)?;

        let words = gst_app::AppSink::builder()
            .caps(&gst::Caps::builder("text/x-raw").field("format", gst::List::new(["utf8", "pango-markup"])).build())
            .callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(|sink| {
                        if let Some(words) = sink.pull_sample().ok().as_ref().and_then(spoken) {
                            say(&words);
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            )
            .build();
        words.set_property("async", false);

        // Low rumbling goes down and the range of voices goes up. What is then
        // still loud is held back, so all of it can be louder.
        let equal = part("equalizer-10bands", &[])?;
        let squeeze = part("audiodynamic", &[("characteristics", "soft-knee"), ("ratio", "1"), ("threshold", "0.2")])?;
        let gain = part("volume", &[])?;
        let slower = part("scaletempo", &[])?;
        let sound = chain(&[&part("audioconvert", &[])?, &equal, &squeeze, &gain, &slower, &part("audioconvert", &[])?, &part("audioresample", &[])?])?;

        let bin = part("playbin", &[("flags", PICTURE_SOUND_WORDS)])?;
        bin.set_property("video-sink", &whole);
        bin.set_property("text-sink", &words);
        bin.set_property("audio-filter", &sound);
        if silent {
            bin.set_property("audio-sink", part("fakesink", &[("sync", "true")])?);
        }
        Ok(Self { bin, folder, canvas, size, balance, equal, squeeze, gain, speed: 1.0, begin: None, playing: false, open: false, about: Event::About { title: String::new(), by: String::new(), album: String::new(), cover: false }, beside: Vec::new(), wanted: true, saying: None })
    }

    fn close(&mut self) {
        let _ = self.bin.set_state(gst::State::Null);
        (self.open, self.playing, self.begin) = (false, false, None);
        if let Ok(mut canvas) = self.canvas.lock() {
            canvas.next = None;
        }
    }

    fn open(&mut self, path: &Path, at: f64, words: Option<&Path>) {
        self.close();
        self.about = Event::About { title: String::new(), by: String::new(), album: String::new(), cover: false };
        let Ok(address) = gst::glib::filename_to_uri(path, None) else { return self.fail("I can't find that any more.") };
        self.bin.set_property("uri", address.as_str());
        self.beside = words.and_then(|path| std::fs::read(path).ok()).map(|bytes| lines(&bytes)).unwrap_or_default();
        (self.wanted, self.saying) = (true, None);
        self.choose(if self.beside.is_empty() { Some(0) } else { None });
        (self.begin, self.playing) = (Some(at), true);
        if self.bin.set_state(gst::State::Paused).is_err() {
            self.fail("I could not start it. It may be damaged.");
        }
    }

    fn fail(&mut self, why: &str) {
        self.close();
        say(&Event::Failed(why.into()));
    }

    fn seconds(&self) -> f64 {
        self.bin.query_position::<gst::ClockTime>().map_or(0.0, |at| at.mseconds() as f64 / 1000.0)
    }

    fn length(&self) -> f64 {
        self.bin.query_duration::<gst::ClockTime>().map_or(0.0, |all| all.mseconds() as f64 / 1000.0)
    }

    fn go(&self, to: f64) {
        let to = gst::ClockTime::from_mseconds((to.max(0.0) * 1000.0) as u64);
        let how = gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE;
        let _ = self.bin.seek(self.speed, how, gst::SeekType::Set, to, gst::SeekType::End, gst::ClockTime::ZERO);
    }

    /// It is ready for the first time: says what is in it, and starts.
    fn begun(&mut self) {
        let Some(at) = self.begin.take() else { return };
        self.open = true;
        let count = |name: &str| self.bin.property::<i32>(name).max(0);
        let names = |count: i32, signal: &str, plain: &str| {
            (0..count)
                .map(|index| {
                    let tags = self.bin.emit_by_name::<Option<gst::TagList>>(signal, &[&index]);
                    let title = tags.as_ref().and_then(|tags| tags.get::<gst::tags::Title>().map(|title| title.get().to_owned()));
                    let language = tags.as_ref().and_then(|tags| tags.get::<gst::tags::LanguageCode>().map(|code| language(code.get())));
                    title.filter(|title| title.len() < 60).or(language).unwrap_or_else(|| format!("{plain} {}", index + 1))
                })
                .collect()
        };
        let mut words: Vec<String> = names(count("n-text"), "get-text-tags", "Words");
        if !self.beside.is_empty() {
            words.insert(0, "From the file beside it".into());
        }
        let opened = Event::Opened { length: self.length(), film: count("n-video") > 0, sounds: names(count("n-audio"), "get-audio-tags", "Sound"), words };
        say(&opened);
        if at > 0.5 || self.speed != 1.0 {
            self.go(at);
        }
        if self.playing {
            let _ = self.bin.set_state(gst::State::Playing);
        }
    }

    /// Which of the words inside the film come out, if any.
    fn choose(&self, which: Option<usize>) {
        self.bin.set_property_from_str("flags", if which.is_some() { PICTURE_SOUND_WORDS } else { PICTURE_SOUND });
        if let Some(which) = which {
            self.bin.set_property("current-text", which as i32);
        }
    }

    /// Shows the words from beside the film when their time has come.
    fn read(&mut self, now: f64) {
        if !self.wanted || self.beside.is_empty() {
            return;
        }
        let next = self.beside.partition_point(|line| line.from <= now).checked_sub(1).filter(|index| self.beside[*index].until > now);
        if next != self.saying {
            self.saying = next;
            if let Some(line) = next.map(|index| &self.beside[index]) {
                say(&Event::Say { text: line.text.clone(), until: line.until });
            }
        }
    }

    fn told(&mut self, command: Command) {
        match command {
            Command::Open { path, at, words } => self.open(&path, at, words.as_deref()),
            Command::Play | Command::Pause => {
                self.playing = command == Command::Play;
                if self.open {
                    let _ = self.bin.set_state(if self.playing { gst::State::Playing } else { gst::State::Paused });
                }
            }
            Command::Go(to) => {
                if self.open {
                    self.go(to);
                }
            }
            Command::Speed(speed) => {
                self.speed = speed.clamp(0.5, 2.0);
                if self.open {
                    self.go(self.seconds());
                }
            }
            Command::Loud(loud) => {
                // Ears judge loudness by its cube, more or less.
                self.bin.set_property("volume", loud.clamp(0.0, 1.5).powi(3));
            }
            Command::Clear(on) => {
                let bands: [f64; 10] = if on { [-18.0, -12.0, -8.0, -4.0, 0.0, 3.0, 6.0, 6.0, 3.0, 0.0] } else { [0.0; 10] };
                for (index, band) in bands.iter().enumerate() {
                    self.equal.set_property(&format!("band{index}"), band);
                }
                self.squeeze.set_property("ratio", if on { 0.35f32 } else { 1.0 });
                self.gain.set_property("volume", if on { 1.35f64 } else { 1.0 });
            }
            Command::Bright(more) => {
                let more = more.clamp(0.0, 1.0);
                self.balance.set_property("brightness", more * 0.25);
                self.balance.set_property("contrast", 1.0 + more * 0.3);
            }
            Command::Words(which) => {
                let more = usize::from(!self.beside.is_empty());
                self.wanted = which == Some(0);
                self.saying = None;
                self.choose(which.and_then(|which| which.checked_sub(more)));
                say(&Event::Say { text: String::new(), until: 0.0 });
            }
            Command::Sound(which) => self.bin.set_property("current-audio", which as i32),
            Command::Room(width, height) => self.size.set_property("caps", room(width, height)),
            Command::Taken => {
                if let Ok(mut canvas) = self.canvas.lock() {
                    canvas.busy = false;
                    canvas.paint();
                }
            }
            Command::Close => self.close(),
        }
    }

    fn heard(&mut self, message: &gst::Message) {
        use gst::MessageView;
        match message.view() {
            MessageView::AsyncDone(_) => self.begun(),
            MessageView::Eos(_) => {
                self.playing = false;
                say(&Event::End);
            }
            MessageView::Error(error) => {
                let why = error.error();
                let missing = why.matches(gst::StreamError::CodecNotFound) || why.matches(gst::CoreError::MissingPlugin) || why.matches(gst::StreamError::TypeNotFound);
                self.fail(match missing {
                    true => "This computer does not have the part that plays this kind of file. A helper can add it: the guide that came with Companion says how.",
                    false if why.matches(gst::ResourceError::NotFound) => "I can't find that any more. It may have been moved or taken out.",
                    false => "I could not play this one. It may be damaged, or not finished downloading.",
                });
            }
            // One part of it can't be played, and the rest can.
            MessageView::Element(element) if element.structure().is_some_and(|about| about.name() == "missing-plugin") => {
                let kind = element.structure().and_then(|about| about.get::<gst::Caps>("detail").ok()).and_then(|caps| caps.structure(0).map(|kind| kind.name().to_string())).unwrap_or_default();
                match kind.split('/').next() {
                    Some("video") => say(&Event::Missing("picture".into())),
                    Some("audio") => say(&Event::Missing("sound".into())),
                    _ => {}
                }
            }
            MessageView::Tag(tag) => {
                let tags = tag.tags();
                let Event::About { title, by, album, cover } = &mut self.about else { return };
                let before = (title.clone(), by.clone(), album.clone(), *cover);
                let clean = |text: &str| text.chars().filter(|letter| !letter.is_control()).take(120).collect::<String>().trim().to_owned();
                // A film's own streams have names such as "Stereo" that are not its title.
                if tags.scope() == gst::TagScope::Global || self.bin.property::<i32>("n-video") <= 0 {
                    if let Some(found) = tags.get::<gst::tags::Title>().filter(|_| title.is_empty()) {
                        *title = clean(found.get());
                    }
                    if let Some(found) = tags.get::<gst::tags::Artist>().filter(|_| by.is_empty()) {
                        *by = clean(found.get());
                    }
                    if let Some(found) = tags.get::<gst::tags::Album>().filter(|_| album.is_empty()) {
                        *album = clean(found.get());
                    }
                }
                if !*cover && let Some(picture) = tags.get::<gst::tags::Image>() {
                    let bytes = picture.get().buffer().and_then(|buffer| buffer.map_readable().ok().map(|bytes| bytes.to_vec()));
                    *cover = bytes.is_some_and(|bytes| bytes.len() < LARGEST_COVER && std::fs::write(self.folder.join("cover"), bytes).is_ok());
                }
                if before != (title.clone(), by.clone(), album.clone(), *cover) {
                    say(&self.about);
                }
            }
            _ => {}
        }
    }
}

/// What to show, and until when.
fn spoken(sample: &gst::Sample) -> Option<Event> {
    let buffer = sample.buffer()?;
    let bytes = buffer.map_readable().ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let marked = sample.caps()?.structure(0)?.get::<&str>("format").is_ok_and(|format| format == "pango-markup");
    let text = if marked { plain(&text) } else { text.into_owned() };
    let from = buffer.pts()?;
    let until = from + buffer.duration().unwrap_or(gst::ClockTime::from_seconds(4));
    let until = sample.segment()?.downcast_ref::<gst::ClockTime>()?.to_stream_time(until).unwrap_or(until);
    let text = text.trim_matches(['\0', '\n', ' ']).to_owned();
    (!text.is_empty()).then(|| Event::Say { text, until: until.mseconds() as f64 / 1000.0 })
}

fn language(code: &str) -> String {
    match code.get(..2).unwrap_or(code) {
        "en" => "English",
        "cy" | "we" => "Welsh",
        "gd" | "gl" => "Gaelic",
        "ga" => "Irish",
        "fr" => "French",
        "de" | "ge" => "German",
        "es" | "sp" => "Spanish",
        "it" => "Italian",
        "pl" | "po" => "Polish",
        "pt" => "Portuguese",
        "pa" => "Punjabi",
        "ur" => "Urdu",
        "hi" => "Hindi",
        "bn" | "be" => "Bengali",
        "gu" => "Gujarati",
        _ => return format!("Language “{code}”"),
    }
    .into()
}

/// One picture from a little way in, for the list of films.
fn still(film: &Path, to: &Path) -> Option<()> {
    let bin = part("playbin", &[("flags", "video")]).ok()?;
    let sink = gst_app::AppSink::builder().max_buffers(1).drop(true).build();
    let parts = [part("videoconvert", &[]).ok()?, part("videoflip", &[("video-direction", "auto")]).ok()?, part("videoconvert", &[]).ok()?, part("videoscale", &[("add-borders", "false")]).ok()?, part("capsfilter", &[]).ok()?];
    let small = gst::Caps::builder("video/x-raw").field("format", "RGB").field("width", gst::IntRange::new(1, 480)).field("height", gst::IntRange::new(1, 360)).field("pixel-aspect-ratio", gst::Fraction::new(1, 1)).build();
    parts[4].set_property("caps", small);
    let filter = chain(&parts.iter().collect::<Vec<_>>()).ok()?;
    let whole = gst::Bin::new();
    whole.add_many([filter.upcast_ref::<gst::Element>(), sink.upcast_ref()]).ok()?;
    filter.link(&sink).ok()?;
    whole.add_pad(&gst::GhostPad::with_target(&filter.static_pad("sink")?).ok()?).ok()?;
    bin.set_property("video-sink", &whole);
    bin.set_property("audio-sink", part("fakesink", &[]).ok()?);
    bin.set_property("uri", gst::glib::filename_to_uri(film, None).ok()?.as_str());
    let picture = (|| {
        let wait = gst::ClockTime::from_seconds(12);
        bin.set_state(gst::State::Paused).ok()?;
        bin.state(wait).0.ok()?;
        let length = bin.query_duration::<gst::ClockTime>()?;
        // Films often begin in the dark.
        bin.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, length / 6).ok()?;
        bin.state(wait).0.ok()?;
        sink.try_pull_preroll(wait)
    })();
    let done = picture.and_then(|sample| {
        let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
        let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
        let (pixels, stride, line) = (frame.plane_data(0).ok()?, info.stride()[0] as usize, info.width() as usize * 3);
        let rows: Vec<u8> = (0..info.height() as usize).flat_map(|row| pixels[row * stride..][..line].iter().copied()).collect();
        image::RgbImage::from_raw(info.width(), info.height(), rows)?.save_with_format(to, image::ImageFormat::Jpeg).ok()
    });
    let _ = bin.set_state(gst::State::Null);
    done
}

pub fn run() {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
    let Some(first) = arguments.next() else { return };
    if gst::init().is_err() {
        return say(&Event::Failed("The part that plays music and films is not on this computer.".into()));
    }
    if first == Path::new("still") {
        let (Some(film), Some(to)) = (arguments.next(), arguments.next()) else { return };
        std::process::exit(if still(&film, &to).is_some() { 0 } else { 1 });
    }
    // Tests have no loudspeaker.
    let silent = std::env::var_os("COMPANION_SILENT").is_some();
    let mut player = match Player::new(first, silent) {
        Ok(player) => player,
        Err(_) => return say(&Event::Failed("A part that plays music and films is missing from this computer. A helper can add it.".into())),
    };
    let (send, commands) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(command) = serde_json::from_str::<Command>(&line)
                && send.send(command).is_err()
            {
                return;
            }
        }
    });
    let Some(bus) = player.bin.bus() else { return };
    let mut told = (f64::NAN, false);
    loop {
        match commands.recv_timeout(Duration::from_millis(40)) {
            Ok(command) => player.told(command),
            Err(RecvTimeoutError::Timeout) => {}
            // The screen has gone.
            Err(RecvTimeoutError::Disconnected) => return player.close(),
        }
        while let Some(message) = bus.pop() {
            player.heard(&message);
        }
        if player.open {
            let now = (player.seconds(), player.playing);
            player.read(now.0);
            if now.1 != told.1 || (now.0 - told.0).abs() >= 0.2 || told.0.is_nan() {
                told = now;
                say(&Event::At { seconds: now.0, playing: now.1 });
            }
        }
    }
}
