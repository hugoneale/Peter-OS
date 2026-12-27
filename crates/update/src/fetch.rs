//! Looks for a newer version, and fetches it. Nothing about the user or the
//! computer is sent: it is the same request a web browser makes.

use crate::{
    Folder, Notice, Version,
    notice::{self, to_hex},
};
use chrono::Local;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

const ADDRESS: &str = match option_env!("COMPANION_TEST_UPDATE_ADDRESS") {
    Some(address) => address,
    None => "https://github.com/hugoneale/Peter-OS/releases",
};
pub const NOTICE: &str = "companion-update.json";
pub const PROGRAM: &str = "CompanionDesktop.exe";

/// Where versions are published, and whose signature is believed.
pub struct Source<'a> {
    pub address: &'a str,
    pub keys: &'a str,
}

pub const PUBLISHED: Source<'static> = Source { address: ADDRESS, keys: notice::KEYS };

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Found {
    Newest,
    /// Fetched, checked and waiting.
    Ready(Version),
    /// The newest was tried before, and did not work here.
    Refused(Version),
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("CompanionDesktop")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        // A slow line may take hours, but not for ever.
        .timeout_recv_body(Some(Duration::from_secs(4 * 3600)))
        .build()
        .into()
}

const NO_ANSWER: &str = "I could not reach the place where new versions are kept. Please check the internet and try again.";

/// Looks for a newer version and, if there is one, fetches it. This can take
/// several minutes. `progress` is told how much has arrived, from 0 to 1.
pub fn look(folder: &Folder, source: &Source, progress: &dyn Fn(f32)) -> Result<Found, String> {
    let disk = |_| "I could not save the new version. The disk may be full.".to_owned();
    fs::create_dir_all(&folder.path).map_err(disk)?;
    // One at a time, whichever process it is.
    let one = fs::File::options().create(true).truncate(false).write(true).open(folder.path.join("fetching")).map_err(disk)?;
    if one.try_lock().is_err() {
        return Err("A new version is already on its way. It will be ready in a few minutes.".into());
    }

    let agent = agent();
    let mut answer = agent.get(format!("{}/latest/download/{NOTICE}", source.address)).call().map_err(|_| NO_ANSWER.to_owned())?;
    let published = answer.body_mut().with_config().limit(64 * 1024).read_to_vec().map_err(|_| NO_ANSWER.to_owned())?;
    let notice = notice::check(&published, source.keys).ok_or("I found something that does not come from the makers of Companion, so I have left it alone. Please tell whoever helps you.")?;
    let state = folder.change(|state| {
        state.checked = Some(Local::now());
        state.clone()
    });
    let state = state.map_err(disk)?;
    if state.refused.iter().any(|refused| refused.version == notice.version) {
        return Ok(Found::Refused(notice.version));
    }
    if !state.wants(notice.version) {
        return Ok(Found::Newest);
    }
    let program = folder.program(notice.version);
    if state.ready.as_ref() != Some(&notice) || !is_whole(&program, &notice) {
        fetch(&agent, source, &notice, &program, progress)?;
        folder.change(|state| {
            state.ready = Some(notice.clone());
            state.tries = 0;
        }).map_err(disk)?;
    }
    folder.tidy();
    Ok(Found::Ready(notice.version))
}

/// Exactly the file that was signed for.
pub fn is_whole(program: &Path, notice: &Notice) -> bool {
    fs::metadata(program).is_ok_and(|meta| meta.len() == notice.size) && sum(program).is_ok_and(|sum| sum.eq_ignore_ascii_case(&notice.sha256))
}

pub fn sum(path: &Path) -> std::io::Result<String> {
    let (mut file, mut sum) = (fs::File::open(path)?, Sha256::new());
    std::io::copy(&mut file, &mut sum)?;
    Ok(to_hex(&sum.finalize()))
}

fn fetch(agent: &ureq::Agent, source: &Source, notice: &Notice, program: &Path, progress: &dyn Fn(f32)) -> Result<(), String> {
    let lost = |_| "The internet connection was lost. I will carry on from there next time.".to_owned();
    let disk = |_| "I could not save the new version. The disk may be full.".to_owned();
    // Named for what it should be, so that a part of one file is never joined to another.
    let part = program.with_file_name(format!("{}.part", &notice.sha256[..16]));
    let mut have = fs::metadata(&part).map_or(0, |meta| meta.len());
    if have > notice.size {
        let _ = fs::remove_file(&part);
        have = 0;
    }
    if have < notice.size {
        let address = format!("{}/download/v{}/{PROGRAM}", source.address, notice.version);
        let answer = agent.get(address).header("Range", format!("bytes={have}-")).call().map_err(|_| NO_ANSWER.to_owned())?;
        if answer.status() != 206 {
            // The whole file is coming, so start again from nothing.
            have = 0;
        }
        let mut save = fs::File::options().create(true).write(true).truncate(have == 0).append(have > 0).open(&part).map_err(disk)?;
        let mut body = answer.into_body().into_with_config().limit(notice.size - have + 1).reader();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            let count = body.read(&mut buffer).map_err(lost)?;
            if count == 0 {
                break;
            }
            save.write_all(&buffer[..count]).map_err(disk)?;
            have += count as u64;
            progress(have as f32 / notice.size as f32);
        }
        save.sync_all().map_err(disk)?;
    }
    if have < notice.size {
        return Err(lost(std::io::ErrorKind::UnexpectedEof.into()));
    }
    if !is_whole(&part, notice) {
        let _ = fs::remove_file(&part);
        return Err("The new version arrived damaged, so I have not used it. I will fetch it again next time.".into());
    }
    let _ = fs::remove_file(program);
    fs::rename(&part, program).map_err(disk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{notice::sign, own};
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    /// A small website with one version on it. Writes down what it was asked for.
    fn website(notice: String, program: Vec<u8>, cut_at: Option<usize>) -> (String, Arc<Mutex<Vec<String>>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            let mut cut_at = cut_at;
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let lines: Vec<String> = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap).take_while(|line| !line.is_empty()).collect();
                log.lock().unwrap().push(lines.join("\n").to_lowercase());
                let from = lines.iter().find_map(|line| line.to_lowercase().strip_prefix("range: bytes=")?.strip_suffix('-')?.parse::<usize>().ok()).unwrap_or(0);
                let (status, body) = if lines[0].contains(NOTICE) { ("200 OK", notice.as_bytes()) } else { ("206 Partial Content", &program[from..]) };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let end = if lines[0].contains(PROGRAM) { cut_at.take().unwrap_or(body.len()) } else { body.len() };
                let _ = stream.write_all(&body[..end]);
            }
        });
        (address, asked)
    }

    fn next() -> Version {
        Version(own().0, own().1 + 1, 0)
    }

    fn signed(version: Version, program: &[u8]) -> (String, String) {
        sign(&Notice { version, size: program.len() as u64, sha256: to_hex(&Sha256::digest(program)), news: "Fixed".into() }, &[7; 32]).unwrap()
    }

    #[test]
    fn a_newer_version_is_fetched_once_and_waits() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        let program = vec![9; 700_000];
        let (notice, keys) = signed(next(), &program);
        let (address, asked) = website(notice, program.clone(), None);
        let source = Source { address: &address, keys: &keys };
        assert_eq!(look(&folder, &source, &|_| ()), Ok(Found::Ready(next())));
        assert_eq!(fs::read(folder.program(next())).unwrap(), program);
        assert_eq!(look(&folder, &source, &|_| ()), Ok(Found::Ready(next())));
        assert_eq!(asked.lock().unwrap().len(), 3, "the program is only fetched the first time");
        folder.change(|state| state.refuse(next(), "It did not start.")).unwrap();
        assert_eq!(look(&folder, &source, &|_| ()), Ok(Found::Refused(next())));
    }

    #[test]
    fn a_download_that_was_cut_off_carries_on() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::new(dir.path());
        let program: Vec<u8> = (0..900_000_u32).map(|at| (at / 7) as u8).collect();
        let (notice, keys) = signed(next(), &program);
        let (address, asked) = website(notice, program.clone(), Some(400_000));
        let source = Source { address: &address, keys: &keys };
        assert!(look(&folder, &source, &|_| ()).is_err());
        assert_eq!(folder.state().ready, None);
        assert_eq!(look(&folder, &source, &|_| ()), Ok(Found::Ready(next())));
        assert_eq!(fs::read(folder.program(next())).unwrap(), program);
        assert!(asked.lock().unwrap().last().unwrap().contains("range: bytes=400000-"));
    }

    #[test]
    fn a_different_program_or_signature_is_never_kept() {
        let program = vec![9; 5000];
        for (sent, wrong_key) in [(vec![8; 5000], false), (vec![9; 6000], false), (program.clone(), true)] {
            let dir = tempfile::tempdir().unwrap();
            let folder = Folder::new(dir.path());
            let (notice, keys) = signed(next(), &program);
            let (address, _) = website(notice, sent, None);
            let keys = if wrong_key { "00".repeat(32) } else { keys };
            assert!(look(&folder, &Source { address: &address, keys: &keys }, &|_| ()).is_err());
            assert!(folder.state().ready.is_none() && !folder.program(next()).exists());
        }
    }

    #[test]
    fn an_older_version_is_never_fetched() {
        let dir = tempfile::tempdir().unwrap();
        let (notice, keys) = signed(Version(0, 0, 1), b"old");
        let (address, asked) = website(notice, b"old".to_vec(), None);
        assert_eq!(look(&Folder::new(dir.path()), &Source { address: &address, keys: &keys }, &|_| ()), Ok(Found::Newest));
        assert_eq!(asked.lock().unwrap().len(), 1);
    }
}
