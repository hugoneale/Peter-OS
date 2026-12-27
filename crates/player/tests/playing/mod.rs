//! The player, started as the main screen starts it, without a loudspeaker.

use companion_core::player::{Command, Event};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

pub struct Playing {
    child: Child,
    tell: ChildStdin,
    events: Receiver<Event>,
    pub folder: tempfile::TempDir,
}

impl Playing {
    pub fn start() -> Self {
        Self::start_with(&[])
    }

    pub fn start_with(settings: &[(&str, &std::path::Path)]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_companion-player")).arg(folder.path()).env("COMPANION_SILENT", "1").envs(settings.iter().copied()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (tell, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (send, events) = channel();
        std::thread::spawn(move || BufReader::new(out).lines().map_while(Result::ok).for_each(|line| drop(send.send(serde_json::from_str(&line).unwrap()))));
        Self { child, tell, events, folder }
    }

    pub fn tell(&mut self, command: &Command) {
        writeln!(self.tell, "{}", serde_json::to_string(command).unwrap()).unwrap();
    }

    /// Goes on until something happens, and takes every picture on the way.
    pub fn until(&mut self, what: &str, is: impl Fn(&Event) -> bool) -> Event {
        let start = Instant::now();
        let mut seen = Vec::new();
        // The first film on a computer that has just started can take many seconds.
        while let Ok(event) = self.events.recv_timeout(Duration::from_secs(40).saturating_sub(start.elapsed())) {
            if matches!(event, Event::Frame { .. }) {
                self.tell(&Command::Taken);
            }
            if is(&event) {
                return event;
            }
            seen.push(event);
        }
        panic!("{what} did not happen: {:?}", &seen[seen.len().saturating_sub(8)..]);
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
