//! Signing in to OpenRouter in the browser, so nobody has to copy a key.
//! The browser comes back to a page on this computer with a code that only this
//! program can exchange for a key.

use crate::agent;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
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

fn secret() -> Option<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn start(wake: impl Fn() + Send + 'static) -> Result<Login, &'static str> {
    const TROUBLE: &str = "I could not start signing in. Please use a key instead.";
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| TROUBLE)?;
    listener.set_nonblocking(true).map_err(|_| TROUBLE)?;
    let port = listener.local_addr().map_err(|_| TROUBLE)?.port();
    let (verifier, state) = secret().zip(secret()).ok_or(TROUBLE)?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let page = format!(
        "https://openrouter.ai/auth?callback_url=http%3A%2F%2Flocalhost%3A{port}%2F{state}&code_challenge={challenge}&code_challenge_method=S256"
    );
    let (send, key) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let result = wait(&listener, &state, &stopped).and_then(|code| exchange(&code, &verifier));
        let _ = send.send(result);
        wake();
    });
    Ok(Login { page, key, stop })
}

fn wait(listener: &TcpListener, state: &str, stop: &AtomicBool) -> Result<String, &'static str> {
    let started = Instant::now();
    while !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(600) {
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(code) = answer(stream, state) {
                    return Ok(code);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(150)),
        }
    }
    Err("Signing in took too long. Please try again.")
}

/// Other pages could also call this address, so the secret path must match.
fn answer(mut stream: TcpStream, state: &str) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut buffer = [0; 4096];
    let count = stream.read(&mut buffer).ok()?;
    let request = String::from_utf8_lossy(&buffer[..count]).into_owned();
    let code = code(&request, state);
    let (status, text) = match &code {
        Some(_) => ("200 OK", "You are signed in. You can close this page and go back to Companion."),
        None => ("404 Not Found", "This page is only for signing in to Companion."),
    };
    let page = format!("<!doctype html><meta charset=utf-8><title>Companion</title><body style=\"font:28px sans-serif;margin:3em\">{text}");
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
    code
}

fn code(request: &str, state: &str) -> Option<String> {
    let target = request.strip_prefix("GET /")?.split(' ').next()?;
    let (path, query) = target.split_once('?')?;
    let code = query.split('&').find_map(|part| part.strip_prefix("code="))?;
    let plain = !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~".contains(c));
    (path == state && plain).then(|| code.to_owned())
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

    #[test]
    fn only_the_right_visit_is_accepted() {
        assert_eq!(code("GET /abc?code=x-1 HTTP/1.1\r\n", "abc").as_deref(), Some("x-1"));
        assert_eq!(code("GET /other?code=x-1 HTTP/1.1\r\n", "abc"), None);
        assert_eq!(code("GET /abc?code=%0a HTTP/1.1\r\n", "abc"), None);
        assert_eq!(code("GET /favicon.ico HTTP/1.1\r\n", "abc"), None);
    }
}
