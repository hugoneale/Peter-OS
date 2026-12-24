//! Claude has its own way of writing a conversation, so it is turned into that
//! here and the answer is turned back.

use crate::{Service, agent, chat::{Problem, Reply, make_reply, plain, read, status}};
use serde_json::{Value, json};

const VERSION: &str = "2026-10-21";
/// If one model declines, another may answer. If thoughts can't be read back,
/// they are left out rather than stopping the conversation.
const EXTRAS: &str = "server-side-fallback-2026-07-01,thinking-binding-controls-2026-08-01";

pub fn ask(service: &Service, key: &str, instructions: &str, said: &[Value], tools: &Value) -> Result<Reply, Problem> {
    let mut body = json!({
        "model": service.model,
        "max_tokens": 8000,
        "system": instructions,
        "messages": messages(said),
        "tools": shaped(tools),
    });
    // Older models know nothing of these, and refuse a request that has them.
    let newest = !["-3-", "-4-", "claude-2"].iter().any(|old| service.model.contains(old));
    if newest {
        body["output_config"] = json!({"effort": "low"});
        body["thinking"] = json!({"type": "adaptive", "block_binding": {"prefix_mismatch_behavior": "drop_block"}});
    }
    if ["fable-5", "opus-5", "sonnet-5"].iter().any(|name| service.model.contains(name)) && service.model != "claude-sonnet-5" {
        body["fallbacks"] = "default".into();
    }
    let request = agent()
        .post(format!("{}/messages", service.address))
        .header("x-api-key", key)
        .header("anthropic-version", VERSION)
        .header("anthropic-beta", EXTRAS);
    let (code, answer) = read(request.send_json(body))?;
    if code != 200 {
        return Err(problem(code, &answer));
    }
    understand(&answer).ok_or(Problem::Trouble)
}

fn problem(code: u16, answer: &Value) -> Problem {
    let words = answer.pointer("/error/message").and_then(Value::as_str).unwrap_or_default();
    if words.contains("credit balance") { Problem::Limit } else { status(code) }
}

pub fn models(service: &Service, key: &str) -> Result<Vec<String>, Problem> {
    let request = agent().get(format!("{}/models?limit=100", service.address)).header("x-api-key", key).header("anthropic-version", VERSION);
    let (code, answer) = read(request.call())?;
    if code != 200 {
        return Err(problem(code, &answer));
    }
    // The newest come first already.
    Ok(answer["data"].as_array().into_iter().flatten().filter_map(|model| model["id"].as_str().map(str::to_owned)).collect())
}

fn shaped(list: &Value) -> Value {
    let shown = |tool: &Value| {
        let tool = &tool["function"];
        json!({"name": tool["name"], "description": tool["description"], "input_schema": tool["parameters"]})
    };
    list.as_array().into_iter().flatten().map(shown).collect()
}

fn messages(said: &[Value]) -> Vec<Value> {
    let mut messages: Vec<Value> = Vec::new();
    for message in said {
        let (role, parts) = match message["role"].as_str() {
            Some("assistant") => ("assistant", assistant(message)),
            Some("tool") => ("user", vec![json!({"type": "tool_result", "tool_use_id": message["tool_call_id"], "content": message["content"]})]),
            _ => ("user", person(&message["content"])),
        };
        // Everything said between two answers belongs in one message.
        match messages.last_mut() {
            Some(last) if last["role"] == role => last["content"].as_array_mut().into_iter().for_each(|content| content.extend(parts.iter().cloned())),
            _ => messages.push(json!({"role": role, "content": parts})),
        }
    }
    messages
}

fn assistant(message: &Value) -> Vec<Value> {
    if let Some(parts) = message["claude"].as_array() {
        return parts.clone();
    }
    let mut parts = Vec::new();
    if let Some(text) = message["content"].as_str().filter(|text| !text.is_empty()) {
        parts.push(json!({"type": "text", "text": text}));
    }
    for call in message["tool_calls"].as_array().into_iter().flatten() {
        let input = call.pointer("/function/arguments").and_then(Value::as_str).and_then(|a| serde_json::from_str::<Value>(a).ok());
        let input = input.filter(Value::is_object).unwrap_or_else(|| json!({}));
        parts.push(json!({"type": "tool_use", "id": call["id"], "name": call["function"]["name"], "input": input}));
    }
    parts
}

fn person(content: &Value) -> Vec<Value> {
    let Some(parts) = content.as_array() else { return vec![json!({"type": "text", "text": content})] };
    let shown = |part: &Value| match part.pointer("/image_url/url").and_then(Value::as_str).and_then(|url| url.split_once(";base64,")) {
        Some((_, data)) => json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}}),
        None => json!({"type": "text", "text": part["text"]}),
    };
    parts.iter().map(shown).collect()
}

fn understand(answer: &Value) -> Option<Reply> {
    let parts = answer["content"].as_array()?;
    let of = |kind: &'static str| parts.iter().filter(move |part| part["type"] == kind);
    if answer["stop_reason"] == "refusal" {
        return None;
    }
    let text = of("text").filter_map(|part| part["text"].as_str()).collect::<String>();
    // An action that was cut off half way must not be carried out.
    let whole = answer["stop_reason"] == "tool_use";
    let calls = of("tool_use").filter(|_| whole).map(|part| (part["id"].clone(), part["name"].clone(), part["input"].clone(), Value::Null));
    let mut reply = make_reply(plain(&text), calls)?;
    if !reply.calls.is_empty() {
        // Claude's own notes have to come back to it exactly as they were.
        reply.raw["claude"] = answer["content"].clone();
    }
    Some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Conversation, chat::tests::service};

    #[test]
    fn claude_answers_and_uses_actions() {
        let content = json!([{"type": "thinking", "thinking": "", "signature": "s"},
            {"type": "tool_use", "id": "a", "name": "open_page", "input": {"page": "photos"}}]);
        let (mut service, thread) = service(vec![
            (200, json!({"stop_reason": "tool_use", "content": content})),
            (200, json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "**Here** they are."}]})),
            (200, json!({"stop_reason": "refusal", "content": []})),
        ]);
        service.id = "claude".into();
        service.model = "claude-opus-5-6".into();
        let mut said = Conversation::default();
        said.person("Show my photos");
        let reply = crate::ask(&service, "secret", "Be kind", &said, &Default::default()).unwrap();
        assert_eq!(reply.calls[0].name, "open_page");
        said.assistant(&reply);
        said.result(&reply.calls[0], "Done");
        said.picture("abc");
        let reply = crate::ask(&service, "secret", "Be kind", &said, &Default::default()).unwrap();
        assert_eq!(reply.text, "Here they are.");
        said.assistant(&reply);
        said.person("And now?");
        assert_eq!(crate::ask(&service, "secret", "Be kind", &said, &Default::default()), Err(Problem::Trouble));
        let sent = thread.join().unwrap();
        assert!(sent[0].contains("x-api-key: secret") && sent[0].contains("input_schema"));
        let body: Value = serde_json::from_str(sent[1].split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body["messages"][1]["content"], content);
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(body["messages"][2]["content"][2]["source"]["data"], "abc");
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert!(!sent[2].contains("signature"), "old notes are not kept for the next question");
    }
}
