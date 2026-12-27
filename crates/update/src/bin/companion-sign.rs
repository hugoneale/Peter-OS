//! Makes the signed notice that goes with a new version. Run when publishing:
//!
//! `companion-sign CompanionDesktop.exe 0.18.0 news.txt companion-update.json`
//!
//! The secret key comes from COMPANION_UPDATE_SECRET, and is never written down.

use companion_update::{Notice, Version, fetch, notice};
use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [program, version, news, out] = args.as_slice() else {
        return Err("Say which program, its version, the file of news, and where to write the notice.".into());
    };
    let program = Path::new(program);
    let version = Version::read(version).ok_or("The version must be three numbers, such as 0.18.0.")?;
    let secret = env::var("COMPANION_UPDATE_SECRET").map_err(|_| "COMPANION_UPDATE_SECRET is not set.")?;
    let secret = notice::from_hex(secret.trim()).ok_or("COMPANION_UPDATE_SECRET must be 64 letters and numbers.")?;
    let news = fs::read_to_string(news)?.trim().chars().take(600).collect();
    let made = Notice { version, size: fs::metadata(program)?.len(), sha256: fetch::sum(program)?, news };
    let (published, key) = notice::sign(&made, &secret)?;
    // Otherwise every computer would refuse it, and nobody would know why.
    if notice::check(published.as_bytes(), notice::KEYS) != Some(made) {
        return Err(format!("Companion would refuse this. The secret key belongs to {key}, which is not in crates/update/key.txt.").into());
    }
    fs::write(out, published)?;
    println!("Signed {version}.");
    Ok(())
}
