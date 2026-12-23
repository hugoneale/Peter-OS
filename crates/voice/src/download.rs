//! Fetches the voice files once. Every file is checked against a fixed
//! fingerprint before it is used, and a broken download carries on where it was.

use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

struct Part {
    address: &'static str,
    size: u64,
    fingerprint: &'static str,
    /// The folder inside the archive, or the file itself.
    result: &'static str,
}

const PARTS: [Part; 3] = [
    // Silero voice detection, MIT.
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
        size: 643_854,
        fingerprint: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
        result: "silero_vad.onnx",
    },
    // Moonshine English speech recognition, MIT.
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-moonshine-base-en-quantized-2026-02-27.tar.bz2",
        size: 111_266_225,
        fingerprint: "43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891",
        result: "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
    },
    // Kokoro voices, Apache 2.0.
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2",
        size: 349_886_476,
        fingerprint: "60703707bc05ccd48d60e1eb723f38b07d6e474795a0b6a588d7220400e0f7a4",
        result: "kokoro-multi-lang-v1_0",
    },
];

#[cfg(target_os = "linux")]
pub(crate) const DETECTOR: &str = PARTS[0].result;
#[cfg(target_os = "linux")]
pub(crate) const RECOGNISER: &str = PARTS[1].result;
#[cfg(target_os = "linux")]
pub(crate) const VOICE: &str = PARTS[2].result;

pub fn is_complete(folder: &Path) -> bool {
    PARTS.iter().all(|part| folder.join(part.result).exists())
}

pub fn megabytes() -> u64 {
    PARTS.iter().map(|part| part.size).sum::<u64>() / 1_000_000
}

/// A download running in the background. Dropping it stops the download.
pub struct Download {
    done: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    result: std::sync::mpsc::Receiver<Result<(), String>>,
}

impl Download {
    pub fn start(folder: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (done, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (send, result) = std::sync::mpsc::channel();
        let (counter, stopped) = (done.clone(), stop.clone());
        std::thread::spawn(move || {
            let _ = send.send(fetch_all(&folder, &counter, &stopped, &wake));
            wake();
        });
        Self { done, stop, result }
    }

    /// From 0 to 1.
    pub fn progress(&self) -> f32 {
        let all: u64 = PARTS.iter().map(|part| part.size).sum();
        (self.done.load(Ordering::Relaxed) as f32 / all as f32).min(1.0)
    }

    pub fn finished(&self) -> Option<Result<(), String>> {
        self.result.try_recv().ok()
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn fetch_all(folder: &Path, done: &AtomicU64, stop: &AtomicBool, wake: &dyn Fn()) -> Result<(), String> {
    let disk = |_| "I could not save the voice. The disk may be full.".to_owned();
    fs::create_dir_all(folder).map_err(disk)?;
    let mut before = 0;
    for part in &PARTS {
        if !folder.join(part.result).exists() {
            let file = folder.join(format!("{}.part", part.result));
            fetch(part, &file, before, done, stop, wake)?;
            if part.address.ends_with(".tar.bz2") {
                unpack(&file, folder, part.result).map_err(disk)?;
                let _ = fs::remove_file(&file);
            } else {
                fs::rename(&file, folder.join(part.result)).map_err(disk)?;
            }
        }
        before += part.size;
        done.store(before, Ordering::Relaxed);
    }
    Ok(())
}

fn fetch(part: &Part, file: &Path, before: u64, done: &AtomicU64, stop: &AtomicBool, wake: &dyn Fn()) -> Result<(), String> {
    let lost = |_| "The internet connection was lost. Press the button to carry on.".to_owned();
    let disk = |_| "I could not save the voice. The disk may be full.".to_owned();
    let mut have = fs::metadata(file).map_or(0, |meta| meta.len());
    if have > part.size {
        let _ = fs::remove_file(file);
        have = 0;
    }
    if have < part.size {
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(std::time::Duration::from_secs(20)))
            .build()
            .into();
        let answer = agent.get(part.address).header("Range", format!("bytes={have}-")).call();
        let answer = answer.map_err(|_| "I could not reach the internet to fetch the voice.".to_owned())?;
        if answer.status() != 206 {
            // The server sent the whole file, so start again from nothing.
            have = 0;
        }
        let mut save = fs::File::options().create(true).write(true).truncate(have == 0).append(have > 0).open(file).map_err(disk)?;
        let mut body = answer.into_body().into_with_config().limit(part.size + 1).reader();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("The download has been stopped.".into());
            }
            let count = body.read(&mut buffer).map_err(lost)?;
            if count == 0 {
                break;
            }
            save.write_all(&buffer[..count]).map_err(disk)?;
            have += count as u64;
            done.store(before + have, Ordering::Relaxed);
            wake();
        }
    }
    if fingerprint(file).map_err(disk)? == part.fingerprint {
        return Ok(());
    }
    let _ = fs::remove_file(file);
    Err("The voice did not download correctly, so I have thrown it away. Please try again.".into())
}

fn fingerprint(file: &Path) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(file)?, &mut hash)?;
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Unpacks beside the final place, then moves it in one step, so a half-finished
/// folder is never mistaken for a complete one.
#[cfg(target_os = "linux")]
fn unpack(archive: &Path, folder: &Path, name: &str) -> std::io::Result<()> {
    let work = folder.join("unpacking");
    let _ = fs::remove_dir_all(&work);
    let reader = bzip2::read::BzDecoder::new(fs::File::open(archive)?);
    tar::Archive::new(reader).unpack(&work)?;
    fs::rename(work.join(name), folder.join(name))?;
    fs::remove_dir_all(work)
}

#[cfg(not(target_os = "linux"))]
fn unpack(_: &Path, _: &Path, _: &str) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
