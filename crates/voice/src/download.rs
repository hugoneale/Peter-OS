//! Fetches the voice files once. Every file is checked against a fixed
//! fingerprint before it is used, and a broken download carries on where it was.

use companion_core::log;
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
    /// The only files wanted from the archive. Empty means all of it.
    keep: &'static [&'static str],
}

const PARTS: &[Part] = &[
    // Silero voice detection, MIT.
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
        size: 643_854,
        fingerprint: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
        result: "silero_vad.onnx",
        keep: &[],
    },
    // Moonshine English speech recognition, MIT.
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-moonshine-base-en-quantized-2026-02-27.tar.bz2",
        size: 111_266_225,
        fingerprint: "43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891",
        result: "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
        keep: &[],
    },
    // Kokoro voices, Apache 2.0.
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2",
        size: 349_886_476,
        fingerprint: "60703707bc05ccd48d60e1eb723f38b07d6e474795a0b6a588d7220400e0f7a4",
        result: "kokoro-multi-lang-v1_0",
        keep: &[],
    },
    // The speech library for Windows: sherpa-onnx, Apache 2.0, and ONNX Runtime, MIT.
    // Linux has it built into the program.
    #[cfg(windows)]
    Part {
        address: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release.tar.bz2",
        size: 33_731_595,
        fingerprint: "111d4a471e049b65137bef589837f4fdcab4d4732cc4e4a7f2412f16063d41bc",
        result: "sherpa-onnx-v2.0.4-win-x64-shared-MT-Release",
        keep: &["lib/onnxruntime.dll", "lib/sherpa-onnx-c-api.dll"],
    },
];

#[cfg(any(target_os = "linux", windows))]
pub(crate) const DETECTOR: &str = PARTS[0].result;
#[cfg(any(target_os = "linux", windows))]
pub(crate) const RECOGNISER: &str = PARTS[1].result;
#[cfg(any(target_os = "linux", windows))]
pub(crate) const VOICE: &str = PARTS[2].result;

/// The folder holding the speech library's DLLs.
#[cfg(windows)]
pub(crate) fn library(folder: &Path) -> PathBuf {
    folder.join(PARTS[3].result)
}

pub fn is_complete(folder: &Path) -> bool {
    PARTS.iter().all(|part| is_here(part, folder))
}

/// How much is still to be fetched.
pub fn megabytes(folder: &Path) -> u64 {
    PARTS.iter().filter(|part| !is_here(part, folder)).map(|part| part.size).sum::<u64>() / 1_000_000
}

fn is_here(part: &Part, folder: &Path) -> bool {
    let result = folder.join(part.result);
    // Security software may take away a single DLL, which must then be fetched again.
    result.exists() && part.keep.iter().all(|file| result.join(file_name(file)).exists())
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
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
    for part in PARTS {
        if !is_here(part, folder) {
            let file = folder.join(format!("{}.part", part.result));
            fetch(part, &file, before, done, stop, wake)?;
            if part.address.ends_with(".tar.bz2") {
                unpack(&file, folder, part).inspect_err(log::because("unpacking the voice")).map_err(disk)?;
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
        let answer = answer.inspect_err(log::because("fetching the voice")).map_err(|_| "I could not reach the internet to fetch the voice.".to_owned())?;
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
            let count = body.read(&mut buffer).inspect_err(log::because("fetching the rest of the voice")).map_err(lost)?;
            if count == 0 {
                break;
            }
            save.write_all(&buffer[..count]).inspect_err(log::because("saving the voice")).map_err(disk)?;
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
#[cfg(any(target_os = "linux", windows))]
fn unpack(archive: &Path, folder: &Path, part: &Part) -> std::io::Result<()> {
    let work = folder.join("unpacking");
    let _ = fs::remove_dir_all(&work);
    let reader = bzip2::read::BzDecoder::new(fs::File::open(archive)?);
    let mut contents = tar::Archive::new(reader);
    if part.keep.is_empty() {
        contents.unpack(&work)?;
    } else {
        let into = work.join(part.result);
        fs::create_dir_all(&into)?;
        for entry in contents.entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            if let Some(file) = part.keep.iter().find(|file| path.ends_with(file)) {
                entry.unpack(into.join(file_name(file)))?;
            }
        }
        if !is_here(part, &work) {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        // What is left of an earlier copy would stop the new one moving into its place.
        let _ = fs::remove_dir_all(folder.join(part.result));
    }
    fs::rename(work.join(part.result), folder.join(part.result))?;
    fs::remove_dir_all(work)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn unpack(_: &Path, _: &Path, _: &Part) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;

    #[test]
    fn only_the_files_wanted_are_unpacked_and_a_missing_one_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("library.part");
        let writer = bzip2::write::BzEncoder::new(fs::File::create(&archive).unwrap(), Default::default());
        let mut pack = tar::Builder::new(writer);
        for name in ["release/bin/tool.exe", "release/bin/speech.dll", "release/lib/speech.dll", "release/lib/speech.lib"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(name.len() as u64);
            header.set_mode(0o755);
            pack.append_data(&mut header, name, name.as_bytes()).unwrap();
        }
        pack.into_inner().unwrap().finish().unwrap();
        let part = Part { address: "", size: 0, fingerprint: "", result: "release", keep: &["lib/speech.dll"] };

        unpack(&archive, folder.path(), &part).unwrap();
        let kept: Vec<_> = fs::read_dir(folder.path().join("release")).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(kept, ["speech.dll"]);
        assert_eq!(fs::read_to_string(folder.path().join("release/speech.dll")).unwrap(), "release/lib/speech.dll");
        assert!(!folder.path().join("unpacking").exists());

        // Taken away, as security software might, it is noticed and can be unpacked again.
        fs::remove_file(folder.path().join("release/speech.dll")).unwrap();
        assert!(!is_here(&part, folder.path()));
        unpack(&archive, folder.path(), &part).unwrap();
        assert!(is_here(&part, folder.path()));
    }
}
