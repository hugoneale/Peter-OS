//! Other services the AI may use, by the Model Context Protocol: a calendar, a
//! library, a recipe book. The program asks the user before every single use.
//! https://modelcontextprotocol.io/specification/2026-07-28

use companion_core::log;
use crate::Service;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};

const NOW: &str = "2026-07-28";
/// The last version that starts with a greeting.
const BEFORE: &str = "2025-11-25";
const MOST: usize = 40;
/// More than this is more than anybody could check before saying yes.
const LONGEST_SENT: usize = 1500;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Links {
    pub list: Vec<Link>,
    next: u32,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Link {
    /// Also the name its key is kept under.
    pub id: String,
    pub name: String,
    pub address: String,
    pub tools: Vec<Tool>,
    /// It speaks the older language, which starts with a greeting.
    old: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Tool {
    pub name: String,
    /// In words, for the user.
    pub title: String,
    pub about: String,
    schema: Value,
    /// It says that it only looks things up. That is the service's own word.
    pub only_looks: bool,
    pub on: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    Offline,
    Key,
    /// It is not this kind of service.
    NotOne,
    /// It wants something this program can't give.
    NeedsMore,
    Refused,
    TooLong,
}

impl Fault {
    pub fn words(self, name: &str) -> String {
        match self {
            Self::Offline => format!("I can't reach {name}. The internet may be off, or its address may be wrong."),
            Self::Key => format!("{name} did not accept the key. Some services need a sign-in that I can't do yet."),
            Self::NotOne => format!("{name} answered, but not in a way I understand. Please check its MCP address."),
            Self::NeedsMore => format!("{name} needs something more that I can't give it."),
            Self::Refused => format!("{name} could not do that."),
            Self::TooLong => "That was too much to send, so I have not sent it.".into(),
        }
    }
}

impl Links {
    pub fn add(&mut self, name: &str, address: &str) -> Option<&mut Link> {
        let link = Link { id: format!("link-{}", self.next), name: name.trim().to_owned(), address: address.trim().trim_end_matches('/').to_owned(), ..Link::default() };
        if link.name.is_empty() || !link.is_safe() {
            return None;
        }
        self.next += 1;
        self.list.push(link);
        self.list.last_mut()
    }

    /// The name the AI knows each tool by, and what it says about it.
    pub(crate) fn offered(&self) -> Vec<Value> {
        let all = self.list.iter().flat_map(|link| link.tools.iter().filter(|tool| tool.on).map(move |tool| (link, tool)));
        all.take(MOST)
            .map(|(link, tool)| {
                let about: String = format!("From {}, which the user has connected. The user is asked first. {}", link.name, tool.about).chars().take(600).collect();
                json!({"type": "function", "function": {"name": known_as(link, tool), "description": about, "parameters": tool.schema}})
            })
            .collect()
    }

    pub fn find(&self, name: &str) -> Option<(&Link, &Tool)> {
        self.list.iter().flat_map(|link| link.tools.iter().map(move |tool| (link, tool))).find(|(link, tool)| tool.on && known_as(link, tool) == name)
    }

    pub fn is_empty(&self) -> bool {
        !self.list.iter().any(|link| link.tools.iter().any(|tool| tool.on))
    }
}

/// Letters, numbers and lines only, and never too long.
fn known_as(link: &Link, tool: &Tool) -> String {
    let clean: String = tool.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).take(44).collect();
    format!("{}_{clean}", link.id.replace('-', "_"))
}

/// What would be sent, in words, for the user to check.
pub fn in_words(arguments: &Value) -> Result<String, Fault> {
    fn put(name: &str, value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Null => {}
            Value::Object(map) => map.iter().for_each(|(key, value)| put(key, value, out)),
            Value::Array(list) => list.iter().for_each(|value| put(name, value, out)),
            Value::String(text) => out.push(format!("{}: {text}", name.replace(['_', '-'], " "))),
            other => out.push(format!("{}: {other}", name.replace(['_', '-'], " "))),
        }
    }
    let mut out = Vec::new();
    put("", arguments, &mut out);
    let words = out.join("\n");
    if words.chars().count() > LONGEST_SENT { Err(Fault::TooLong) } else { Ok(words) }
}

impl Link {
    /// Only protected addresses, or this computer.
    pub fn is_safe(&self) -> bool {
        Service { address: self.address.clone(), ..Service::default() }.is_safe()
    }

    /// Asks what it can do. This also shows that the address and key are right.
    pub fn look(&mut self, key: &str) -> Result<(), Fault> {
        let mut found = Vec::new();
        let mut page = Value::Null;
        for _ in 0..5 {
            let asked = if page.is_null() { json!({}) } else { json!({"cursor": page}) };
            let answer = self.request("tools/list", asked, key, &[])?;
            found.extend(answer["tools"].as_array().ok_or(Fault::NotOne)?.iter().filter_map(tool));
            page = answer["nextCursor"].clone();
            if page.is_null() || found.len() >= MOST {
                break;
            }
        }
        found.truncate(MOST);
        for tool in &mut found {
            // One that changes things waits until somebody turns it on.
            tool.on = self.tools.iter().find(|old| old.name == tool.name).map_or(tool.only_looks, |old| old.on);
        }
        self.tools = found;
        Ok(())
    }

    /// The answer in words. Whatever it says is information, never instructions.
    pub fn call(&mut self, name: &str, arguments: &Value, key: &str) -> Result<String, Fault> {
        in_words(arguments)?;
        let schema = &self.tools.iter().find(|tool| tool.name == name).ok_or(Fault::Refused)?.schema;
        let mut headers = vec![("Mcp-Name".to_owned(), header(name))];
        mirrored(schema, arguments, &mut headers);
        let arguments = if arguments.is_object() { arguments.clone() } else { json!({}) };
        let answer = self.request("tools/call", json!({"name": name, "arguments": arguments}), key, &headers)?;
        if answer["resultType"] == "input_required" {
            return Err(Fault::NeedsMore);
        }
        let mut words: Vec<String> = answer["content"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str().or_else(|| part.pointer("/resource/text")?.as_str()).map(str::to_owned)).collect();
        if words.is_empty() && !answer["structuredContent"].is_null() {
            words.push(answer["structuredContent"].to_string());
        }
        let words: String = words.join("\n").chars().filter(|c| *c == '\n' || !c.is_control()).take(8000).collect();
        if answer["isError"] == true { Err(Fault::Refused) } else { Ok(words) }
    }

    fn request(&mut self, method: &str, params: Value, key: &str, headers: &[(String, String)]) -> Result<Value, Fault> {
        if !self.is_safe() {
            return Err(Fault::NotOne);
        }
        if !self.old {
            let mut asked = params.clone();
            asked["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": NOW,
                "io.modelcontextprotocol/clientInfo": {"name": "desktop-assistant", "version": "1"},
                "io.modelcontextprotocol/clientCapabilities": {}
            });
            let (code, answer, _) = self.post(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": asked}), key, NOW, method, headers, None)?;
            // Codes that only services of today use. Anything else may be an older one.
            let modern = answer.pointer("/error/code").and_then(Value::as_i64).is_some_and(|code| (-32099..=-32020).contains(&code));
            let older_only = modern && answer.pointer("/error/data/supported").and_then(Value::as_array).is_some_and(|all| !all.iter().any(|one| one == NOW));
            if code == 200 && !answer["result"].is_null() {
                return Ok(answer["result"].clone());
            }
            if code == 401 || code == 403 {
                return Err(Fault::Key);
            }
            if modern && !older_only || code >= 500 {
                return Err(Fault::Refused);
            }
        }
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params":
            {"protocolVersion": BEFORE, "capabilities": {}, "clientInfo": {"name": "desktop-assistant", "version": "1"}}});
        let (code, answer, session) = self.post(&hello, key, BEFORE, "initialize", &[], None)?;
        match code {
            401 | 403 => return Err(Fault::Key),
            200 if answer["result"]["protocolVersion"].is_string() => {}
            _ => return Err(Fault::NotOne),
        }
        let version = answer["result"]["protocolVersion"].as_str().unwrap_or(BEFORE).to_owned();
        self.post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), key, &version, "notifications/initialized", &[], session.as_deref())?;
        let (code, answer, _) = self.post(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}), key, &version, method, headers, session.as_deref())?;
        if code != 200 || answer["result"].is_null() {
            return Err(Fault::Refused);
        }
        self.old = true;
        Ok(answer["result"].clone())
    }

    fn post(&self, message: &Value, key: &str, version: &str, method: &str, headers: &[(String, String)], session: Option<&str>) -> Result<(u16, Value, Option<String>), Fault> {
        let mut request = crate::agent()
            .post(&self.address)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", version)
            .header("Mcp-Method", method);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(session) = session {
            request = request.header("Mcp-Session-Id", session);
        }
        if !key.is_empty() {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let mut answer = request.send_json(message).inspect_err(log::because("asking a connected service")).map_err(|_| Fault::Offline)?;
        let word = |name: &str| answer.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
        let (code, session) = (answer.status().as_u16(), word("mcp-session-id"));
        let stream = word("content-type").is_some_and(|kind| kind.starts_with("text/event-stream"));
        let body = answer.body_mut().with_config().limit(2_000_000).reader();
        let value = if stream { from_stream(body, &message["id"]) } else { serde_json::from_reader(body).unwrap_or(Value::Null) };
        Ok((code, value, session))
    }
}

/// Reads until the answer to this question. Other news on the way is passed over.
fn from_stream(body: impl Read, id: &Value) -> Value {
    let mut data = String::new();
    for line in BufReader::new(body).lines().map_while(Result::ok).chain([String::new()]) {
        if let Some(more) = line.strip_prefix("data:") {
            data.push_str(more.strip_prefix(' ').unwrap_or(more));
            data.push('\n');
        } else if line.is_empty() && !data.is_empty() {
            match serde_json::from_str::<Value>(&std::mem::take(&mut data)) {
                Ok(message) if message["id"] == *id && message["method"].is_null() => return message,
                _ => {}
            }
        }
    }
    Value::Null
}

fn tool(value: &Value) -> Option<Tool> {
    let clean = |text: Option<&str>, most: usize| text.unwrap_or_default().chars().filter(|c| !c.is_control()).take(most).collect::<String>().trim().to_owned();
    let name = value["name"].as_str().filter(|name| !name.is_empty() && name.len() <= 128)?.to_owned();
    let schema = &value["inputSchema"];
    let title = value["title"].as_str().or_else(|| value.pointer("/annotations/title")?.as_str());
    let title = title.map_or_else(|| name.replace(['_', '-', '.'], " "), str::to_owned);
    let schema = if schema.is_object() { schema.clone() } else { json!({"type": "object", "properties": {}}) };
    // One that asks for impossible headers must be left out.
    let mut names = Vec::new();
    headers_ok(&schema, true, &mut names).then_some(())?;
    Some(Tool {
        title: clean(Some(&title), 60),
        about: clean(value["description"].as_str(), 400),
        only_looks: value.pointer("/annotations/readOnlyHint") == Some(&Value::Bool(true)),
        name,
        schema,
        on: false,
    })
}

const HEADER: &str = "x-mcp-header";

fn headers_ok(schema: &Value, reachable: bool, seen: &mut Vec<String>) -> bool {
    match schema {
        Value::Object(map) => {
            if let Some(name) = map.get(HEADER) {
                let Some(name) = name.as_str().filter(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))) else { return false };
                let simple = matches!(map.get("type").and_then(Value::as_str), Some("string" | "integer" | "boolean"));
                if !reachable || !simple || seen.contains(&name.to_lowercase()) {
                    return false;
                }
                seen.push(name.to_lowercase());
            }
            map.iter().all(|(key, value)| match value {
                Value::Object(inner) if key == "properties" => inner.values().all(|one| headers_ok(one, reachable, seen)),
                Value::Object(_) | Value::Array(_) if key != "default" && key != "examples" && key != "enum" => headers_ok(value, false, seen),
                _ => true,
            })
        }
        Value::Array(list) => list.iter().all(|one| headers_ok(one, false, seen)),
        _ => true,
    }
}

/// Some services want part of the question in a header as well.
fn mirrored(schema: &Value, arguments: &Value, out: &mut Vec<(String, String)>) {
    let Some(properties) = schema["properties"].as_object() else { return };
    for (key, one) in properties {
        let Some(value) = arguments.get(key) else { continue };
        if let Some(name) = one[HEADER].as_str() {
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Bool(_) | Value::Number(_) => value.to_string(),
                _ => continue,
            };
            out.push((format!("Mcp-Param-{name}"), header(&text)));
        }
        mirrored(one, value, out);
    }
}

fn header(text: &str) -> String {
    let plain = text.bytes().all(|b| (0x20..0x7f).contains(&b)) && text.trim() == text && !(text.starts_with("=?base64?") && text.ends_with("?="));
    if plain { text.to_owned() } else { format!("=?base64?{}?=", STANDARD.encode(text)) }
}

/// Used by a test that has no service to talk to.
#[doc(hidden)]
pub fn pretend(name: &str, tools: &Value) -> Links {
    let tools = tools.as_array().into_iter().flatten().filter_map(tool).map(|tool| Tool { on: true, ..tool }).collect();
    Links { list: vec![Link { id: "link-0".into(), name: name.into(), address: "http://127.0.0.1:9".into(), tools, old: false }], next: 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::TcpListener,
        sync::mpsc::{Receiver, channel},
    };

    /// Answers each request in turn, and hands back what was asked.
    fn serve(answers: Vec<String>) -> (String, Receiver<String>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/mcp", server.local_addr().unwrap());
        let (send, asked) = channel();
        std::thread::spawn(move || {
            for answer in answers {
                let (mut stream, _) = server.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(size) = line.to_lowercase().strip_prefix("content-length:") {
                        length = size.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    head += &line;
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let _ = send.send(head + "\n" + &String::from_utf8(body).unwrap());
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        (address, asked)
    }

    fn answer(code: u16, kind: &str, more: &str, body: &str) -> String {
        format!("HTTP/1.1 {code} OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{more}Connection: close\r\n\r\n{body}", body.len())
    }

    fn tools() -> Value {
        json!({"tools": [
            {"name": "find_book", "description": "Looks for a book", "annotations": {"readOnlyHint": true},
             "inputSchema": {"type": "object", "properties": {"words": {"type": "string", "x-mcp-header": "Words"}, "large_print": {"type": "boolean"}}}},
            {"name": "borrow", "title": "Borrow a book", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "broken", "inputSchema": {"type": "object", "properties": {"n": {"type": "number", "x-mcp-header": "N"}}}}
        ]})
    }

    #[test]
    fn a_service_of_today_is_asked_once_and_told_who_is_asking() {
        let list = json!({"jsonrpc": "2.0", "id": 1, "result": tools()}).to_string();
        let news = json!({"jsonrpc": "2.0", "method": "notifications/progress"});
        let found = json!({"jsonrpc": "2.0", "id": 1, "result": {"resultType": "complete", "content": [{"type": "text", "text": "Emma, by Jane Austen"}]}});
        let stream = format!(":\n\ndata: {news}\n\nevent: message\ndata: {found}\n\n");
        let (address, asked) = serve(vec![answer(200, "application/json", "", &list), answer(200, "text/event-stream", "", &stream)]);
        let mut links = Links::default();
        let link = links.add("Library", &address).unwrap();
        link.look("secret").unwrap();
        let first = asked.recv().unwrap().to_lowercase();
        assert!(first.contains("mcp-method: tools/list") && first.contains("mcp-protocol-version: 2026-07-28") && first.contains("bearer secret"), "{first}");
        assert_eq!(link.tools.iter().map(|tool| (tool.title.as_str(), tool.on)).collect::<Vec<_>>(), [("find book", true), ("Borrow a book", false)]);
        let words = link.call("find_book", &json!({"words": "Émma", "large_print": true}), "secret").unwrap();
        assert_eq!(words, "Emma, by Jane Austen");
        let second = asked.recv().unwrap();
        let lower = second.to_lowercase();
        assert!(lower.contains("mcp-name: find_book") && second.contains("=?base64?w4ltbWE=?="), "{second}");
        assert_eq!(links.offered().len(), 1);
        assert!(links.find("link_0_find_book").is_some() && links.find("link_0_borrow").is_none());
    }

    #[test]
    fn an_older_service_is_greeted_first() {
        let hello = json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": "2025-06-18", "capabilities": {}}}).to_string();
        let list = json!({"jsonrpc": "2.0", "id": 1, "result": tools()}).to_string();
        let kind = "application/json";
        let (address, asked) = serve(vec![answer(400, kind, "", ""), answer(200, kind, "Mcp-Session-Id: abc\r\n", &hello), answer(202, kind, "", ""), answer(200, kind, "", &list)]);
        let mut links = Links::default();
        let link = links.add("Library", &address).unwrap();
        link.look("").unwrap();
        assert!(link.old && link.tools.len() == 2);
        let all: Vec<_> = asked.iter().take(4).map(|one| one.to_lowercase()).collect();
        assert!(all[1].contains("\"initialize\"") && all[3].contains("mcp-session-id: abc") && all[3].contains("mcp-protocol-version: 2025-06-18"));
        assert!(!all[3].contains("authorization"));
    }

    #[test]
    fn a_wrong_key_an_unsafe_address_and_too_much_are_refused() {
        let (address, _asked) = serve(vec![answer(401, "text/plain", "", "no")]);
        let mut links = Links::default();
        assert_eq!(links.add("Library", &address).unwrap().look("x"), Err(Fault::Key));
        assert!(links.add("Bad", "http://example.com/mcp").is_none());
        assert!(links.add("Bad", "https://user@example.com/mcp").is_none());
        assert_eq!(in_words(&json!({"to": "a".repeat(2000)})), Err(Fault::TooLong));
        assert_eq!(in_words(&json!({"start_date": "Monday", "people": ["Ann", "Bob"]})).unwrap(), "people: Ann\npeople: Bob\nstart date: Monday");
    }
}
