//! Private connections to mail servers. The server must prove who it is before
//! a password or a single word of an email is sent.

use crate::account::{Safety, Server, Trouble};
use rustls::{ClientConfig, ClientConnection, StreamOwned, pki_types::ServerName};
use rustls_platform_verifier::BuilderVerifierExt;
use std::{
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::{Arc, OnceLock},
    time::Duration,
};

pub type Line = StreamOwned<ClientConnection, TcpStream>;

fn config() -> Option<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Option<Arc<ClientConfig>>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            // The same one that every other private connection here uses.
            #[allow(deprecated)]
            let maker = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()));
            let maker = maker.with_safe_default_protocol_versions().ok()?.with_platform_verifier().ok()?;
            Some(Arc::new(maker.with_no_client_auth()))
        })
        .clone()
}

fn plain(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, Duration::from_secs(8)) {
            Ok(stream) => {
                stream.set_read_timeout(Some(Duration::from_secs(40)))?;
                stream.set_write_timeout(Some(Duration::from_secs(40)))?;
                return Ok(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// One line, read a letter at a time so that nothing after it is swallowed.
/// Anything sent early would otherwise be trusted as if it had been private.
fn line(stream: &mut impl Read) -> io::Result<String> {
    let mut line = Vec::new();
    let mut letter = [0];
    while line.len() < 4000 {
        stream.read_exact(&mut letter)?;
        if letter[0] == b'\n' {
            return Ok(String::from_utf8_lossy(&line).trim_end().to_owned());
        }
        line.push(letter[0]);
    }
    Err(io::ErrorKind::InvalidData.into())
}

/// Opens the connection as far as the point where names and passwords may be
/// sent. The server's greeting has been read.
pub fn open(server: &Server, sending: bool) -> Result<Line, Trouble> {
    let away = |_| Trouble::Offline(server.host.clone());
    let closed = || Trouble::NotPrivate(server.host.clone());
    let mut stream = plain(&server.host, server.port).map_err(away)?;
    if server.safety == Safety::Upgraded {
        upgrade(&mut stream, sending).map_err(away)?.then_some(()).ok_or_else(closed)?;
    }
    let name = ServerName::try_from(server.host.clone()).map_err(|_| closed())?;
    let mut talk = ClientConnection::new(config().ok_or_else(closed)?, name).map_err(|_| closed())?;
    while talk.is_handshaking() {
        match talk.complete_io(&mut stream) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return Err(closed()),
            Err(error) => return Err(away(error)),
        }
    }
    Ok(StreamOwned::new(talk, stream))
}

fn upgrade(stream: &mut TcpStream, sending: bool) -> io::Result<bool> {
    if sending {
        reply(stream)?;
        stream.write_all(b"EHLO localhost\r\n")?;
        reply(stream)?;
        stream.write_all(b"STARTTLS\r\n")?;
        return Ok(reply(stream)?.starts_with("220"));
    }
    line(stream)?;
    stream.write_all(b"a0 STARTTLS\r\n")?;
    for _ in 0..20 {
        let line = line(stream)?;
        if let Some(answer) = line.strip_prefix("a0 ") {
            return Ok(answer.to_uppercase().starts_with("OK"));
        }
    }
    Ok(false)
}

/// The last line of an answer from a sending server.
fn reply(stream: &mut impl Read) -> io::Result<String> {
    for _ in 0..60 {
        let line = line(stream)?;
        if line.as_bytes().get(3) != Some(&b'-') {
            return Ok(line);
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

/// Whether a mail server is there and can prove who it is. Nothing is sent
/// that says who is asking.
pub fn greets(server: &Server) -> bool {
    let sending = matches!(server.port, 465 | 587 | 25);
    let Ok(mut door) = open(server, sending) else { return false };
    if server.safety == Safety::Upgraded {
        return true;
    }
    line(&mut door).is_ok_and(|line| line.starts_with(if sending { "220" } else { "* OK" }))
}
