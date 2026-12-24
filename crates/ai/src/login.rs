//! Signing in to OpenRouter or ChatGPT, so nobody has to copy a key.
//! The browser comes back to a page on this computer with a code that only this
//! program can exchange for a key.

use crate::{agent, chatgpt};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

/// A sign-in that is waiting for the browser. Dropping it cancels it.
pub struct Login {
    /// The page to open in the browser.
    pub page: String,
    key: Receiver<Result<String, &'static str>>,
    stop: Arc<AtomicBool>,
}

impl Login {
    pub fn finished(&self) -> Option<Result<String, &'static str>> {
        self.key.try_recv().ok()
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn secret() -> Option<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(URL_SAFE_NO_PAD.encode(bytes))
}

/// `folder` is where this computer's ChatGPT registration is kept.
pub fn start(id: &str, folder: &Path, wake: impl Fn() + Send + 'static) -> Result<Login, &'static str> {
    if id == "chatgpt" { chatgpt::start(folder, wake) } else { openrouter(wake) }
}

/// Waits on another thread for the browser to come back, then finishes.
pub fn login(
    page: String,
    listener: TcpListener,
    wake: impl Fn() + Send + 'static,
    accept: impl Fn(&str) -> Option<Visit> + Send + 'static,
    finish: impl FnOnce(Visit) -> Result<String, &'static str> + Send + 'static,
) -> Login {
    let (send, key) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let result = wait(&listener, &accept, &stopped).and_then(finish);
        let _ = send.send(result);
        wake();
    });
    Login { page, key, stop }
}

/// The parts of the address the browser came back to.
pub type Visit = Vec<(String, String)>;

pub fn part<'a>(visit: &'a Visit, name: &str) -> Option<&'a str> {
    visit.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

fn openrouter(wake: impl Fn() + Send + 'static) -> Result<Login, &'static str> {
    const TROUBLE: &str = "I could not start signing in. Please use a key instead.";
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| TROUBLE)?;
    listener.set_nonblocking(true).map_err(|_| TROUBLE)?;
    let port = listener.local_addr().map_err(|_| TROUBLE)?.port();
    let (verifier, state) = secret().zip(secret()).ok_or(TROUBLE)?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let page = format!(
        "https://openrouter.ai/auth?callback_url=http%3A%2F%2Flocalhost%3A{port}%2F{state}&code_challenge={challenge}&code_challenge_method=S256"
    );
    let accept = move |request: &str| visit(request, &state).filter(|visit| part(visit, "code").is_some());
    Ok(login(page, listener, wake, accept, move |visit| exchange(part(&visit, "code").unwrap_or_default(), &verifier)))
}

fn wait(listener: &TcpListener, accept: &impl Fn(&str) -> Option<Visit>, stop: &AtomicBool) -> Result<Visit, &'static str> {
    let started = Instant::now();
    while !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(600) {
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(visit) = answer(stream, accept) {
                    return Ok(visit);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(150)),
        }
    }
    Err("Signing in took too long. Please try again.")
}

/// Other pages could also call this address, so the secret in it must match.
fn answer(mut stream: TcpStream, accept: &impl Fn(&str) -> Option<Visit>) -> Option<Visit> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut buffer = [0; 16384];
    let count = stream.read(&mut buffer).ok()?;
    let visit = accept(&String::from_utf8_lossy(&buffer[..count]));
    let (status, text) = match &visit {
        Some(_) => ("200 OK", "Thank you. You can close this page and go back to Companion."),
        None => ("404 Not Found", "This page is only for signing in to Companion."),
    };
    let page = format!("<!doctype html><meta charset=utf-8><title>Companion</title><body style=\"font:28px sans-serif;margin:3em\">{text}");
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
    visit
}

pub fn visit(request: &str, wanted: &str) -> Option<Visit> {
    let target = request.strip_prefix("GET /")?.split(' ').next()?;
    let (path, query) = target.split_once('?')?;
    // Only ordinary letters and signs. Nothing here is ever put in a page.
    let clean = |text: &str| text.chars().all(|c| c == ' ' || c.is_ascii_graphic() && !"<>\"'\\".contains(c));
    let parts = query.split('&').filter_map(|part| part.split_once('=')).filter_map(|(key, value)| Some((key.to_owned(), decode(value)?)));
    let visit: Visit = parts.filter(|(_, value)| !value.is_empty() && clean(value)).collect();
    (path == wanted).then_some(visit)
}

/// `None` for anything that is not proper.
fn decode(text: &str) -> Option<String> {
    let text = text.replace('+', " ");
    let mut bytes = text.bytes();
    let mut plain = Vec::new();
    while let Some(byte) = bytes.next() {
        plain.push(match byte {
            b'%' => {
                let pair = [bytes.next()?, bytes.next()?];
                u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?
            }
            other => other,
        });
    }
    String::from_utf8(plain).ok()
}

fn exchange(code: &str, verifier: &str) -> Result<String, &'static str> {
    const TROUBLE: &str = "OpenRouter did not finish signing you in. Please try again.";
    let body = json!({"code": code, "code_verifier": verifier, "code_challenge_method": "S256"});
    let mut answer = agent().post("https://openrouter.ai/api/v1/auth/keys").send_json(body).map_err(|_| TROUBLE)?;
    let answer: Value = answer.body_mut().read_json().map_err(|_| TROUBLE)?;
    answer["key"].as_str().map(str::to_owned).ok_or(TROUBLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(request: &str, wanted: &str) -> Option<String> {
        part(&visit(request, wanted)?, "code").map(str::to_owned)
    }

    #[test]
    fn only_the_right_visit_is_accepted() {
        assert_eq!(code("GET /abc?code=x-1 HTTP/1.1\r\n", "abc").as_deref(), Some("x-1"));
        assert_eq!(code("GET /other?code=x-1 HTTP/1.1\r\n", "abc"), None);
        assert_eq!(code("GET /abc?code=%0a HTTP/1.1\r\n", "abc"), None);
        assert_eq!(code("GET /abc?code=4%2F0Ab-c&state=x HTTP/1.1\r\n", "abc").as_deref(), Some("4/0Ab-c"));
        assert_eq!(code("GET /favicon.ico HTTP/1.1\r\n", "abc"), None);
    }
}
