//! Ideas for a search of the internet, from DuckDuckGo. Only used by somebody who
//! has switched this on, because what is typed is sent while it is being typed.

const SERVICE: &str = "https://duckduckgo.com/ac/";

/// Searches that other people make and that begin like this one.
pub fn ideas(typed: &str) -> Vec<String> {
    ideas_from(SERVICE, typed)
}

fn ideas_from(service: &str, typed: &str) -> Vec<String> {
    let answer = crate::agent().get(service).query("type", "list").query("q", typed).call();
    let text = answer.ok().and_then(|mut answer| answer.body_mut().with_config().limit(100_000).read_to_string().ok());
    text.map_or_else(Vec::new, |text| read(&text))
}

/// The answer looks like ["roses", ["roses are red", "roses for shade"]].
fn read(text: &str) -> Vec<String> {
    let Ok((_, found)) = serde_json::from_str::<(String, Vec<String>)>(text) else { return Vec::new() };
    let tidy = |idea: String| idea.chars().filter(|c| !c.is_control()).take(100).collect::<String>();
    found.into_iter().map(tidy).filter(|idea| !idea.trim().is_empty()).take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn ideas_are_read_and_anything_strange_is_not() {
        assert_eq!(read(r#"["ros",["roses","rose\u0007 pruning",""]]"#), ["roses", "rose pruning"]);
        assert!(read("<html>").is_empty() && read(r#"{"a":1}"#).is_empty());
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/ac/", server.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut asked = [0; 2000];
            let size = stream.read(&mut asked).unwrap();
            let body = r#"["rose p",["rose pruning"]]"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            String::from_utf8_lossy(&asked[..size]).lines().next().unwrap().to_owned()
        });
        assert_eq!(ideas_from(&address, "rose p"), ["rose pruning"]);
        assert_eq!(asked.join().unwrap(), "GET /ac/?type=list&q=rose%20p HTTP/1.1");
    }
}
