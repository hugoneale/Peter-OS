//! Plays with Media Foundation, the part of Windows that plays films.

use crate::{
    LARGEST_COVER, clean,
    disc,
    effect::{Effect, Wish},
    inside, language, say,
};
use companion_core::player::{Command, Event, Line, is_on_disc, lines, plain};
use std::{
    fs::File,
    io::BufRead,
    os::windows::fs::FileExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HMODULE, PROPERTYKEY, RECT, S_OK},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        },
        Media::MediaFoundation::*,
        Storage::EnhancedStorage::{PKEY_Music_AlbumTitle, PKEY_Music_Artist, PKEY_ThumbnailStream, PKEY_Title},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IStream, StructuredStorage::*},
            Variant::VT_STREAM,
        },
        UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName},
    },
    core::{BOOL, BSTR, GUID, HRESULT, HSTRING, Interface, PWSTR, Ref, Result, implement},
};

/// What there is to act upon. News from a film carries the number of that film,
/// as some of it can come after the next one was opened.
enum Heard {
    Told(Command),
    /// The screen has gone.
    Alone,
    Engine { film: u32, what: MF_MEDIA_ENGINE_EVENT, about: usize, code: HRESULT },
    Words { film: u32, text: String, until: f64 },
}

#[implement(IMFMediaEngineNotify)]
struct Ears {
    send: Sender<Heard>,
    film: u32,
}

impl IMFMediaEngineNotify_Impl for Ears_Impl {
    fn EventNotify(&self, event: u32, about: usize, code: u32) -> Result<()> {
        let _ = self.send.send(Heard::Engine { film: self.film, what: MF_MEDIA_ENGINE_EVENT(event as i32), about, code: HRESULT(code as i32) });
        Ok(())
    }
}

#[implement(IMFTimedTextNotify)]
struct Reader {
    send: Sender<Heard>,
    film: u32,
}

impl IMFTimedTextNotify_Impl for Reader_Impl {
    fn TrackAdded(&self, _: u32) {}
    fn TrackRemoved(&self, _: u32) {}
    fn TrackSelected(&self, _: u32, _: BOOL) {}
    fn TrackReadyStateChanged(&self, _: u32) {}
    fn Error(&self, _: MF_TIMED_TEXT_ERROR_CODE, _: HRESULT, _: u32) {}
    fn Reset(&self) {}

    fn Cue(&self, event: MF_TIMED_TEXT_CUE_EVENT, _: f64, cue: Ref<IMFTimedTextCue>) {
        let Some(cue) = cue.as_ref().filter(|_| event == MF_TIMED_TEXT_CUE_EVENT_ACTIVE) else { return };
        // SAFETY: only reads, and each text is ours to free.
        let (text, until) = unsafe {
            let rows: Vec<String> = (0..cue.GetLineCount()).filter_map(|row| cue.GetLine(row).ok()?.GetText().ok().map(|text| ours(text))).collect();
            let lasts = cue.GetDuration();
            (rows.join("\n"), cue.GetStartTime() + if lasts.is_finite() && lasts > 0.0 { lasts } else { 4.0 })
        };
        let text = plain(&text).trim_matches(['\0', '\n', ' ']).to_owned();
        if !text.is_empty() {
            let _ = self.send.send(Heard::Words { film: self.film, text, until });
        }
    }
}

/// SAFETY: the text must be one that Windows made for us, and is not used again.
unsafe fn ours(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: as above.
    unsafe {
        let words = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast()));
        words
    }
}

/// The graphics card, which unpacks the film and makes each picture the right size.
struct Card {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    share: IMFDXGIDeviceManager,
    /// Where a picture is made, where it can be read from, and how large they are.
    place: Option<(ID3D11Texture2D, ID3D11Texture2D, (u32, u32))>,
}

impl Card {
    fn new() -> Result<Self> {
        let make = |kind| {
            let (mut device, mut context) = (None, None);
            // SAFETY: fills in the two places it is given.
            unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
            device.zip(context).ok_or_else(windows::core::Error::empty)
        };
        // Without a card that can, the computer does it by itself, more slowly.
        let (device, context) = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
        // SAFETY: the player's own threads use the card as well, which this allows.
        unsafe {
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let (mut key, mut share) = (0, None);
            MFCreateDXGIDeviceManager(&mut key, &mut share)?;
            let share = share.ok_or_else(windows::core::Error::empty)?;
            share.ResetDevice(&device, key)?;
            Ok(Self { device, context, share, place: None })
        }
    }

    fn place(&mut self, size: (u32, u32)) -> Result<(ID3D11Texture2D, ID3D11Texture2D)> {
        if let Some((made, read, _)) = self.place.as_ref().filter(|(.., now)| *now == size) {
            return Ok((made.clone(), read.clone()));
        }
        let make = |usage, bind: i32, cpu: i32| {
            let about = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: usage,
                BindFlags: bind as u32,
                CPUAccessFlags: cpu as u32,
                MiscFlags: 0,
            };
            let mut texture = None;
            // SAFETY: fills in the place it is given.
            unsafe { self.device.CreateTexture2D(&about, None, Some(&mut texture))? };
            texture.ok_or_else(windows::core::Error::empty)
        };
        let made = make(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0, 0)?;
        let read = make(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0)?;
        self.place = Some((made.clone(), read.clone(), size));
        Ok((made, read))
    }
}

struct Player {
    folder: PathBuf,
    file: File,
    card: Card,
    send: Sender<Heard>,
    engine: Option<IMFMediaEngineEx>,
    text: Option<IMFTimedText>,
    film: u32,
    wish: Arc<Wish>,
    silent: bool,
    speed: f64,
    /// As the engine has it, which is never more than 1.
    loud: f64,
    bright: f32,
    room: (u32, u32),
    /// Where to begin, until it has.
    begin: Option<f64>,
    playing: bool,
    open: bool,
    path: PathBuf,
    /// Which streams of the film are sounds.
    sounds: Vec<u32>,
    /// There is a picture that has not been shown.
    fresh: bool,
    /// The screen is still looking at the last one.
    busy: bool,
    /// Words that we show ourselves, from a file beside the film and from inside
    /// it, each with its name, and which of them are wanted.
    own: Vec<(String, Vec<Line>)>,
    wanted: Option<usize>,
    saying: Option<usize>,
}

impl Player {
    fn new(folder: PathBuf, silent: bool, send: Sender<Heard>) -> std::result::Result<Self, Box<dyn std::error::Error>> {
        let file = File::options().write(true).create(true).truncate(true).open(folder.join("picture"))?;
        let wish = Arc::new(Wish::default());
        wish.louder.store(1f32.to_bits(), Relaxed);
        Ok(Self {
            folder,
            file,
            card: Card::new()?,
            send,
            engine: None,
            text: None,
            film: 0,
            wish,
            silent,
            speed: 1.0,
            loud: 1.0,
            bright: 0.0,
            room: (1280, 720),
            begin: None,
            playing: false,
            open: false,
            path: PathBuf::new(),
            sounds: Vec::new(),
            fresh: false,
            busy: false,
            own: Vec::new(),
            wanted: None,
            saying: None,
        })
    }

    fn close(&mut self) {
        self.text = None;
        if let Some(engine) = self.engine.take() {
            // SAFETY: nothing uses it after this.
            let _ = unsafe { engine.Shutdown() };
        }
        self.film += 1;
        (self.open, self.playing, self.begin, self.fresh) = (false, false, None, false);
        self.sounds.clear();
    }

    /// A new engine for each film, so that nothing is left over from the last one.
    fn engine(&mut self, path: &Path) -> Result<()> {
        // SAFETY: these are made and filled in on this thread, and the engine
        // keeps what it is given for as long as it needs it.
        unsafe {
            let (film, name) = if is_on_disc(path) {
                // Windows chooses how to play it by the ending of its name.
                (MFCreateMFByteStreamOnStream(&disc::stream(path)?)?, "song.wav".into())
            } else {
                (MFCreateFile(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE, &HSTRING::from(path))?, path.to_string_lossy())
            };
            let mut about = None;
            MFCreateAttributes(&mut about, 3)?;
            let about = about.ok_or_else(windows::core::Error::empty)?;
            let ears: IMFMediaEngineNotify = Ears { send: self.send.clone(), film: self.film }.into();
            about.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &ears)?;
            about.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &self.card.share)?;
            about.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine: IMFMediaEngineEx = factory.CreateInstance(0, &about)?.cast()?;
            self.engine = Some(engine.clone());
            let _ = engine.InsertAudioEffect(&Effect::new(self.wish.clone()), true);
            engine.SetMuted(self.silent)?;
            engine.SetVolume(self.loud)?;
            engine.SetDefaultPlaybackRate(self.speed)?;
            // Words inside the film are read by a part that older computers lack.
            let mut text = std::ptr::null_mut();
            if MFGetService(&engine, &MF_MEDIA_ENGINE_TIMEDTEXT, &IMFTimedText::IID, &mut text).is_ok() && !text.is_null() {
                let text = IMFTimedText::from_raw(text);
                let reader: IMFTimedTextNotify = Reader { send: self.send.clone(), film: self.film }.into();
                let _ = text.RegisterNotifications(&reader);
                let _ = text.SetInBandEnabled(true);
                self.text = Some(text);
            }
            engine.SetSourceFromByteStream(&film, &BSTR::from(name.as_ref()))
        }
    }

    fn open(&mut self, path: &Path, at: f64, words: Option<&Path>) {
        self.close();
        self.path = path.into();
        let beside = words.and_then(|path| std::fs::read(path).ok()).map(|bytes| lines(&bytes)).filter(|lines| !lines.is_empty());
        self.own = beside.map(|lines| ("From the file beside it".into(), lines)).into_iter().collect();
        for words in Some(path).filter(|path| !is_on_disc(path)).and_then(|path| File::open(path).ok()).map(|mut film| inside::words(&mut film)).unwrap_or_default() {
            let name = if words.language == "und" { format!("Words {}", self.own.len() + 1) } else { language(&words.language) };
            self.own.push((name, words.lines));
        }
        (self.wanted, self.saying) = ((!self.own.is_empty()).then_some(0), None);
        (self.begin, self.playing) = (Some(at), true);
        if let Err(error) = self.engine(path) {
            self.fail(if is_on_disc(path) { UNREADABLE } else if [ERROR_FILE_NOT_FOUND.to_hresult(), ERROR_PATH_NOT_FOUND.to_hresult()].contains(&error.code()) { GONE } else { "I could not start it. It may be damaged." });
        }
    }

    fn fail(&mut self, why: &str) {
        self.close();
        say(&Event::Failed(why.into()));
    }

    fn seconds(&self) -> f64 {
        // SAFETY: only reads.
        self.engine.as_ref().map_or(0.0, |engine| unsafe { engine.GetCurrentTime() })
    }

    fn length(&self) -> f64 {
        // SAFETY: only reads. Some films do not know, and say that they never end.
        self.engine.as_ref().map(|engine| unsafe { engine.GetDuration() }).filter(|length| length.is_finite()).unwrap_or_default()
    }

    /// SAFETY of all of these: the engine lives on this thread, and is told one thing.
    fn go(&self, to: f64) {
        if let Some(engine) = &self.engine {
            let _ = unsafe { engine.SetCurrentTime(to.max(0.0)) };
        }
    }

    fn play_or_wait(&self) {
        if let Some(engine) = &self.engine {
            let _ = unsafe { if self.playing { engine.Play() } else { engine.Pause() } };
        }
    }

    /// Something that one stream of the film says about itself.
    fn part<T>(&self, stream: u32, key: &GUID, read: impl FnOnce(&PROPVARIANT) -> Result<T>) -> Option<T> {
        // SAFETY: the answer is ours, and is freed after it was read.
        unsafe {
            let mut value = self.engine.as_ref()?.GetStreamAttribute(stream, key).ok()?;
            let read = read(&value).ok();
            let _ = PropVariantClear(&mut value);
            read
        }
    }

    /// It is ready for the first time: says what is in it, and starts.
    fn begun(&mut self) {
        let (Some(at), Some(engine)) = (self.begin.take(), self.engine.clone()) else { return };
        self.open = true;
        // SAFETY: only reads.
        let (count, picture, sound) = unsafe { (engine.GetNumberOfStreams().unwrap_or(0), engine.HasVideo().as_bool(), engine.HasAudio().as_bool()) };
        let kinds: Vec<GUID> = (0..count).map(|stream| self.part(stream, &MF_MT_MAJOR_TYPE, |kind| unsafe { PropVariantToGUID(kind) }).unwrap_or_default()).collect();
        self.sounds = (0..count).filter(|stream| kinds[*stream as usize] == MFMediaType_Audio).collect();
        let text = |value: &PROPVARIANT| unsafe { PropVariantToStringAlloc(value).map(|text| ours(text)) };
        let named = |title: Option<String>, code: Option<String>, plain: String| {
            let title = title.map(|title| clean(&title)).filter(|title| !title.is_empty() && title.len() < 60);
            title.or(code.filter(|code| !code.is_empty() && code != "und").map(|code| language(&code))).unwrap_or(plain)
        };
        let sounds = self.sounds.iter().enumerate().map(|(index, stream)| named(self.part(*stream, &MF_SD_STREAM_NAME, text), self.part(*stream, &MF_SD_LANGUAGE, text), format!("Sound {}", index + 1))).collect();
        let more = self.own.len();
        let more = self.tracks().iter().enumerate().map(|(index, track)| unsafe { named(track.GetLabel().ok().map(|text| ours(text)), track.GetLanguage().ok().map(|text| ours(text)), format!("Words {}", more + index + 1)) }).collect::<Vec<_>>();
        let words = self.own.iter().map(|(name, _)| name.clone()).chain(more).collect();
        say(&Event::Opened { length: self.length(), film: picture, sounds, words });
        if kinds.contains(&MFMediaType_Video) && !picture {
            say(&Event::Missing("picture".into()));
        }
        if !self.sounds.is_empty() && !sound {
            say(&Event::Missing("sound".into()));
        }
        self.choose(if self.own.is_empty() { Some(0) } else { None });
        // SAFETY: tells it one thing.
        let _ = unsafe { engine.SetPlaybackRate(self.speed) };
        if at > 0.5 {
            self.go(at);
        }
        self.play_or_wait();
        self.about(picture);
    }

    fn tracks(&self) -> Vec<IMFTimedTextTrack> {
        // SAFETY: only reads.
        unsafe { self.text.as_ref().and_then(|text| text.GetTextTracks().ok()).map(|all| (0..all.GetLength()).filter_map(|index| all.GetTrack(index).ok()).collect()).unwrap_or_default() }
    }

    /// Which of the words inside the film come out, if any.
    fn choose(&self, which: Option<usize>) {
        let Some(text) = &self.text else { return };
        for (index, track) in self.tracks().iter().enumerate() {
            // SAFETY: tells it one thing.
            let _ = unsafe { text.SelectTrack(track.GetId(), which == Some(index)) };
        }
    }

    /// Its name, who made it, and its cover, as Windows knows them.
    fn about(&self, film: bool) {
        // The screen has read the names on a disc already.
        if is_on_disc(&self.path) {
            return;
        }
        // SAFETY: each answer is ours, and is freed after it was read.
        let found = unsafe {
            let Ok(about) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(self.path.as_path()), None, GPS_DEFAULT) else { return };
            let text = |key: &PROPERTYKEY| {
                let Ok(mut value) = about.GetValue(key) else { return String::new() };
                let text = PropVariantToStringAlloc(&value).map(|text| ours(text)).unwrap_or_default();
                let _ = PropVariantClear(&mut value);
                clean(&text)
            };
            let cover = || {
                let mut value = about.GetValue(&PKEY_ThumbnailStream).ok()?;
                let stream = (value.Anonymous.Anonymous.vt == VT_STREAM).then(|| (*value.Anonymous.Anonymous.Anonymous.pStream).clone()).flatten();
                let bytes = stream.and_then(|stream| all_of(&stream));
                let _ = PropVariantClear(&mut value);
                std::fs::write(self.folder.join("cover"), bytes?).ok()
            };
            (text(&PKEY_Title), text(&PKEY_Music_Artist), text(&PKEY_Music_AlbumTitle), !film && cover().is_some())
        };
        let (title, by, album, cover) = found;
        if cover || [&title, &by, &album].iter().any(|text| !text.is_empty()) {
            say(&Event::About { title, by, album, cover });
        }
    }

    /// The picture that should be seen now, no larger than there is room for.
    fn picture(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        let engine = self.engine.clone()?;
        let (mut wide, mut high, mut across, mut down) = (0, 0, 0, 0);
        // SAFETY: fills in the numbers it is given.
        unsafe {
            engine.GetNativeVideoSize(Some(&mut wide), Some(&mut high)).ok()?;
            let _ = engine.GetVideoAspectRatio(Some(&mut across), Some(&mut down));
        }
        let size = fit((wide, high), (across, down), self.room)?;
        let (made, read) = self.card.place(size).ok()?;
        let to = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        let line = size.0 as usize * 4;
        let mut pixels = Vec::with_capacity(line * size.1 as usize);
        // SAFETY: both textures are of this size, and what is read is ours
        // between mapping and unmapping.
        unsafe {
            engine.TransferVideoFrame(&made, None, &to, Some(&MFARGB { rgbAlpha: 255, ..Default::default() })).ok()?;
            self.card.context.CopyResource(&read, &made);
            let mut seen = D3D11_MAPPED_SUBRESOURCE::default();
            self.card.context.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut seen)).ok()?;
            for row in 0..size.1 as usize {
                pixels.extend_from_slice(std::slice::from_raw_parts(seen.pData.cast::<u8>().add(row * seen.RowPitch as usize), line));
            }
            self.card.context.Unmap(&read, 0);
        }
        let brighter: [u8; 256] = std::array::from_fn(|part| (part as f32 * (1.0 + self.bright * 0.3) + self.bright * 0.25 * 255.0).min(255.0) as u8);
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let [blue, green, red, _] = *pixel;
            *pixel = [brighter[red as usize], brighter[green as usize], brighter[blue as usize], 255];
        }
        Some((size.0, size.1, pixels))
    }

    /// Whether the film has moved on to another picture.
    fn moved(&self) -> bool {
        let mut when = 0;
        // SAFETY: fills in the number. Asked for by hand, as only this tells "no" from "yes".
        self.engine.as_ref().is_some_and(|engine| unsafe { (engine.vtable().base__.OnVideoStreamTick)(engine.as_raw(), &mut when) } == S_OK)
    }

    fn paint(&mut self) {
        self.fresh |= self.open && self.moved();
        if self.busy || !self.fresh {
            return;
        }
        self.fresh = false;
        let Some((width, height, pixels)) = self.picture() else { return };
        let (mut rest, mut at) = (pixels.as_slice(), 0);
        while !rest.is_empty() {
            match self.file.seek_write(rest, at) {
                Ok(count) if count > 0 => {
                    rest = &rest[count..];
                    at += count as u64;
                }
                _ => return,
            }
        }
        self.busy = true;
        say(&Event::Frame { width, height });
    }

    /// Shows the words that Windows leaves to us when their time has come.
    fn read(&mut self, now: f64) {
        let Some((_, lines)) = self.wanted.and_then(|which| self.own.get(which)) else { return };
        let next = lines.partition_point(|line| line.from <= now).checked_sub(1).filter(|index| lines[*index].until > now);
        if next != self.saying {
            self.saying = next;
            if let Some(line) = next.map(|index| &lines[index]) {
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
                    self.play_or_wait();
                }
            }
            Command::Go(to) => {
                if self.open {
                    self.go(to);
                }
            }
            Command::Speed(speed) => {
                self.speed = speed.clamp(0.5, 2.0);
                if let Some(engine) = &self.engine {
                    // SAFETY: tells it one thing.
                    let _ = unsafe { engine.SetPlaybackRate(self.speed) };
                }
            }
            Command::Loud(loud) => {
                // Ears judge loudness by its cube, more or less.
                let loud = loud.clamp(0.0, 1.5).powi(3);
                self.loud = loud.min(1.0);
                self.wish.louder.store((loud.max(1.0) as f32).to_bits(), Relaxed);
                if let Some(engine) = &self.engine {
                    // SAFETY: tells it one thing.
                    let _ = unsafe { engine.SetVolume(self.loud) };
                }
            }
            Command::Clear(on) => self.wish.clear.store(on, Relaxed),
            Command::Bright(more) => {
                self.bright = more.clamp(0.0, 1.0) as f32;
                self.fresh = self.open;
            }
            Command::Words(which) => {
                let more = self.own.len();
                self.wanted = which.filter(|which| *which < more);
                self.saying = None;
                self.choose(which.and_then(|which| which.checked_sub(more)));
                say(&Event::Say { text: String::new(), until: 0.0 });
            }
            Command::Sound(which) => {
                if let Some(engine) = self.engine.as_ref().filter(|_| which < self.sounds.len()) {
                    // SAFETY: tells it which streams to play.
                    unsafe {
                        for (index, stream) in self.sounds.iter().enumerate() {
                            let _ = engine.SetStreamSelection(*stream, index == which);
                        }
                        let _ = engine.ApplyStreamSelections();
                    }
                }
            }
            Command::Room(width, height) => {
                self.room = (width.clamp(160, 1920), height.clamp(120, 1080));
                self.fresh = self.open;
            }
            Command::Taken => self.busy = false,
            Command::Close => self.close(),
        }
    }

    fn heard(&mut self, what: MF_MEDIA_ENGINE_EVENT, about: usize, code: HRESULT) {
        match what {
            MF_MEDIA_ENGINE_EVENT_CANPLAY => self.begun(),
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                self.playing = false;
                say(&Event::End);
            }
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                companion_core::log::fault("playing a film or song", &code);
                if cfg!(debug_assertions) {
                    eprintln!("the engine says {code:?}, {about}");
                }
                let missing = [MF_E_TOPO_CODEC_NOT_FOUND, MF_E_UNSUPPORTED_BYTESTREAM_TYPE, MF_E_INVALIDMEDIATYPE].contains(&code) || about == MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED.0 as usize && self.is_known();
                // A film goes on without sound, but a song has nothing else.
                let no_sound = [MF_E_NO_AUDIO_PLAYBACK_DEVICE, MF_E_AUDIO_PLAYBACK_DEVICE_INVALIDATED, MF_E_AUDIO_SERVICE_NOT_RUNNING].contains(&code)
                    // Windows says only that there is no way out for the sound. SAFETY: only counts.
                    || code == MF_E_CANNOT_CREATE_SINK && unsafe { windows::Win32::Media::Audio::waveOutGetNumDevs() } == 0;
                self.fail(match missing {
                    _ if no_sound => "I can't find any loudspeakers or headphones to play this through. Please check that they are plugged in and switched on.",
                    _ if is_on_disc(&self.path) => UNREADABLE,
                    true => "This computer does not have the part that plays this kind of file. A helper can add it: the guide that came with Companion says how.",
                    false if !self.path.exists() => GONE,
                    false => "I could not play this one. It may be damaged, or not finished downloading.",
                });
            }
            _ => {}
        }
    }

    /// Whether it begins as films and music do, and so is not damaged at once.
    fn is_known(&self) -> bool {
        let mut start = [0; 12];
        let read = File::open(&self.path).and_then(|file| file.seek_read(&mut start, 0)).is_ok();
        read && (start[4..8] == *b"ftyp" || [&b"\x1aE\xdf\xa3"[..], b"RIFF", b"OggS", b"fLaC", b"FLV", b"\x00\x00\x01\xba", b"\x30\x26\xb2\x75"].iter().any(|kind| start.starts_with(kind)))
    }
}

const UNREADABLE: &str = "I can't read this disc. Take it out, wipe it from the middle outwards with a soft cloth, and put it in again.";
const GONE: &str = "I can't find that any more. It may have been moved or taken out.";

/// The largest size of the film's own shape that fits in the room, without making it larger.
fn fit((wide, high): (u32, u32), (across, down): (u32, u32), room: (u32, u32)) -> Option<(u32, u32)> {
    if wide == 0 || high == 0 {
        return None;
    }
    // The dots of some films, such as those from discs, are not square.
    let shape = if across > 0 && down > 0 { f64::from(across) / f64::from(down) } else { f64::from(wide) / f64::from(high) };
    let (wide, high) = (f64::from(high) * shape, f64::from(high));
    let scale = (f64::from(room.0) / wide).min(f64::from(room.1) / high).min(1.0);
    Some(((wide * scale).round().max(1.0) as u32, (high * scale).round().max(1.0) as u32))
}

fn all_of(stream: &IStream) -> Option<Vec<u8>> {
    let (mut all, mut part) = (Vec::new(), vec![0u8; 65_536]);
    loop {
        let mut count = 0;
        // SAFETY: fills in no more than there is room for.
        unsafe { stream.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut count)) }.ok().ok()?;
        if count == 0 {
            return (!all.is_empty()).then_some(all);
        }
        all.extend_from_slice(&part[..count as usize]);
        if all.len() > LARGEST_COVER {
            return None;
        }
    }
}

/// One picture from a little way in, for the list of films.
fn still(film: &Path, to: &Path) -> Option<()> {
    let (send, heard) = channel();
    let folder = to.with_extension("folder");
    std::fs::create_dir_all(&folder).ok()?;
    let mut player = Player::new(folder.clone(), true, send).ok()?;
    let picture = one_picture(&mut player, &heard, film);
    player.close();
    drop(player);
    let _ = std::fs::remove_dir_all(folder);
    let (width, height, pixels) = picture?;
    let plain = pixels.as_chunks::<4>().0.iter().flat_map(|[red, green, blue, _]| [*red, *green, *blue]).collect();
    image::RgbImage::from_raw(width, height, plain)?.save_with_format(to, image::ImageFormat::Jpeg).ok()
}

fn one_picture(player: &mut Player, heard: &Receiver<Heard>, film: &Path) -> Option<(u32, u32, Vec<u8>)> {
    player.room = (480, 360);
    player.engine(film).ok()?;
    let until = Instant::now() + Duration::from_secs(20);
    let wait = |for_what: MF_MEDIA_ENGINE_EVENT| {
        while let Ok(news) = heard.recv_timeout(until.saturating_duration_since(Instant::now())) {
            match news {
                Heard::Engine { what, .. } if what == for_what => return Some(()),
                Heard::Engine { what: MF_MEDIA_ENGINE_EVENT_ERROR, .. } => return None,
                _ => {}
            }
        }
        None
    };
    wait(MF_MEDIA_ENGINE_EVENT_CANPLAY)?;
    // SAFETY: only reads.
    if !unsafe { player.engine.as_ref()?.HasVideo() }.as_bool() {
        return None;
    }
    // Films often begin in the dark.
    player.go(player.length() / 6.0);
    // Windows does not get there until it is asked for pictures.
    let (mut there, mut seen) = (false, false);
    while !(there && seen) {
        if Instant::now() > until {
            return None;
        }
        match heard.recv_timeout(Duration::from_millis(10)) {
            Ok(Heard::Engine { what: MF_MEDIA_ENGINE_EVENT_SEEKED, .. }) => there = true,
            Ok(Heard::Engine { what: MF_MEDIA_ENGINE_EVENT_ERROR, .. }) => return None,
            _ => {}
        }
        seen |= player.moved();
    }
    player.picture()
}

pub fn run(arguments: Vec<PathBuf>) {
    let mut arguments = arguments.into_iter();
    let Some(first) = arguments.next() else { return };
    // SAFETY: once, before anything else, for all of this program.
    let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().and_then(|()| MFStartup(MF_VERSION, MFSTARTUP_FULL)) };
    if ready.is_err() {
        return say(&Event::Failed("The part of Windows that plays music and films is not on this computer. A helper can add it: it is called the Media Feature Pack.".into()));
    }
    if first == Path::new("still") {
        let (Some(film), Some(to)) = (arguments.next(), arguments.next()) else { return };
        std::process::exit(if still(&film, &to).is_some() { 0 } else { 1 });
    }
    let (send, heard) = channel();
    // Tests have no loudspeaker.
    let silent = std::env::var_os("COMPANION_SILENT").is_some();
    let mut player = match Player::new(first, silent, send.clone()) {
        Ok(player) => player,
        Err(_) => return say(&Event::Failed("A part that plays music and films is missing from this computer. A helper can add it.".into())),
    };
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
            if let Ok(command) = serde_json::from_str::<Command>(&line)
                && send.send(Heard::Told(command)).is_err()
            {
                return;
            }
        }
        let _ = send.send(Heard::Alone);
    });
    let mut told = (f64::NAN, false);
    loop {
        // A film has a new picture many times a second.
        let wait = Duration::from_millis(if player.open && player.playing { 8 } else { 40 });
        match heard.recv_timeout(wait) {
            Ok(Heard::Told(command)) => player.told(command),
            Ok(Heard::Engine { film, what, about, code }) if film == player.film => player.heard(what, about, code),
            Ok(Heard::Words { film, text, until }) if film == player.film => say(&Event::Say { text, until }),
            Ok(Heard::Alone) | Err(RecvTimeoutError::Disconnected) => return player.close(),
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        player.paint();
        if player.open {
            let length = player.length();
            // Without loudspeakers the clock can run on past the end by itself.
            if player.playing && length > 0.0 && player.seconds() > length + 1.0 {
                player.playing = false;
                player.play_or_wait();
                say(&Event::End);
            }
            let now = (if length > 0.0 { player.seconds().min(length) } else { player.seconds() }, player.playing);
            player.read(now.0);
            if now.1 != told.1 || (now.0 - told.0).abs() >= 0.2 || told.0.is_nan() {
                told = now;
                say(&Event::At { seconds: now.0, playing: now.1 });
            }
        }
    }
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
}
