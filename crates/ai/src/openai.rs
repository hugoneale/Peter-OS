//! OpenAI's newer way of asking, used with a key and with a ChatGPT sign-in.

use companion_core::log;
use crate::{Service, agent, chat::{Problem, Reply, make_reply, plain, status}};
use serde_json::{Value, json};

pub fn ask(service: &Service, key: &str, instructions: &str, said: &[Value], tools: &Value) -> Result<Reply, Problem> {
    let body = json!({
        "model": service.model,
        "instructions": instructions,
        "input": said.iter().flat_map(items).collect::<Vec<_>>(),
        "tools": shaped(tools),
        // Nothing is to be kept there.
        "store": false,
        "stream": true,
    });
    let request = agent().post(format!("{}/responses", service.address)).header("Authorization", format!("Bearer {key}"));
    let mut answer = request.send_json(body).inspect_err(log::because("asking OpenAI")).map_err(|_| Problem::Offline)?;
    let code = answer.status().as_u16();
    let text = answer.body_mut().with_config().limit(8_000_000).read_to_string().inspect_err(log::because("reading the answer of OpenAI")).map_err(|_| Problem::Offline)?;
    if code != 200 {
        return Err(status(code));
    }
    understand(&text)
}

fn shaped(list: &Value) -> Value {
    let shown = |tool: &Value| {
        let tool = &tool["function"];
        json!({"type": "function", "name": tool["name"], "description": tool["description"], "parameters": tool["parameters"], "strict": false})
    };
    list.as_array().into_iter().flatten().map(shown).collect()
}

fn items(message: &Value) -> Vec<Value> {
    let content = &message["content"];
    match message["role"].as_str() {
        Some("tool") => vec![json!({"type": "function_call_output", "call_id": message["tool_call_id"], "output": content})],
        Some("assistant") => {
            let words = content.as_str().filter(|text| !text.is_empty()).map(|text| json!({"role": "assistant", "content": text}));
            let calls = message["tool_calls"].as_array().into_iter().flatten().map(|call| {
                json!({"type": "function_call", "call_id": call["id"], "name": call["function"]["name"], "arguments": call["function"]["arguments"]})
            });
            words.into_iter().chain(calls).collect()
        }
        _ => {
            let Some(parts) = content.as_array() else { return vec![json!({"role": "user", "content": content})] };
            let shown = |part: &Value| match part.pointer("/image_url/url") {
                Some(url) => json!({"type": "input_image", "image_url": url}),
                None => json!({"type": "input_text", "text": part["text"]}),
            };
            vec![json!({"role": "user", "content": parts.iter().map(shown).collect::<Vec<_>>()})]
        }
    }
}

/// The answer arrives as a list of events. It only counts once it is complete.
fn understand(events: &str) -> Result<Reply, Problem> {
    let (mut items, mut complete) = (Vec::new(), false);
    for event in events.lines().filter_map(|line| line.strip_prefix("data:")).filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok()) {
        match event["type"].as_str() {
            Some("response.output_item.done") => items.push(event["item"].clone()),
            Some("response.completed") => {
                complete = true;
                if let Some(output) = event.pointer("/response/output").and_then(Value::as_array).filter(|output| !output.is_empty()) {
                    items.clone_from(output);
                }
            }
            Some("response.failed" | "error") => {
                let reason = event.pointer("/response/error/code").or_else(|| event.get("code")).and_then(Value::as_str).unwrap_or_default();
                let limit = reason.contains("limit") || reason.contains("quota") || reason.contains("usage_unavailable");
                return Err(if limit { Problem::Limit } else { Problem::Trouble });
            }
            _ => {}
        }
    }
    if !complete {
        return Err(Problem::Trouble);
    }
    let words = items.iter().filter(|item| item["type"] == "message").flat_map(|item| item["content"].as_array().into_iter().flatten());
    let text = words.filter_map(|part| part["text"].as_str().or_else(|| part["refusal"].as_str())).collect::<String>();
    let calls = items
        .iter()
        .filter(|item| item["type"] == "function_call")
        .map(|item| (item["call_id"].clone(), item["name"].clone(), item["arguments"].clone(), Value::Null));
    make_reply(plain(&text), calls).ok_or(Problem::Trouble)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Conversation;

    #[test]
    fn events_become_an_answer() {
        let call = json!({"type": "function_call", "call_id": "c", "name": "open_page", "arguments": "{\"page\":\"photos\"}"});
        let done = json!({"type": "response.output_item.done", "item": call});
        let end = json!({"type": "response.completed", "response": {"output": []}});
        let reply = understand(&format!("event: x\ndata: {done}\n\ndata: {end}\n\n")).unwrap();
        assert_eq!((reply.calls[0].name.as_str(), &reply.calls[0].arguments["page"]), ("open_page", &json!("photos")));
        assert_eq!(understand(&format!("data: {done}\n\n")), Err(Problem::Trouble), "cut off half way");
        let failed = json!({"type": "response.failed", "response": {"error": {"code": "subscription_sharing_usage_limit_exceeded"}}});
        assert_eq!(understand(&format!("data: {failed}\n\n")), Err(Problem::Limit));

        let mut said = Conversation::default();
        said.person("Show my photos");
        said.assistant(&reply);
        said.result(&reply.calls[0], "Done");
        said.picture("abc");
        let sent: Vec<Value> = said.list().iter().flat_map(items).collect();
        assert_eq!(sent.iter().map(|item| item["type"].as_str().unwrap_or("message")).collect::<Vec<_>>(),
            ["message", "function_call", "function_call_output", "message"]);
        assert_eq!(sent[3]["content"][1]["type"], "input_image");
    }
}
