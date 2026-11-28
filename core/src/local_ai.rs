//! A local AI model for automatic albums (SPECIFICATION section 7): anything with the OpenAI-compatible chat API at
//! a local address (Ollama's default is `http://localhost:11434`, LM Studio's `http://localhost:1234`). The app sends
//! each suggested album's facts (never a photo, unless asked for a vision model later) and asks for a better name
//! and whether it's worth keeping, as JSON with a fixed schema. Nothing is sent until the user picks a model.

use crate::albums::Planned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// The model's answer for one suggestion.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Named {
    /// The suggestion's name as the app gave it.
    pub suggested: String,
    /// The name the model proposes.
    pub name: String,
    /// False when the model thinks the album isn't worth making.
    pub keep: bool,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(3)).timeout_read(Duration::from_secs(300)).build()
}

fn base(url: &str) -> String {
    url.trim().trim_end_matches('/').trim_end_matches("/v1").to_string()
}

/// The models the local server offers (`GET /v1/models`).
pub fn models(url: &str) -> Result<Vec<String>, String> {
    let v: Value = agent()
        .get(&format!("{}/v1/models", base(url)))
        .call()
        .map_err(|e| format!("No local model server answered at {url} ({e})."))?
        .into_json()
        .map_err(|e| e.to_string())?;
    Ok(v.get("data").and_then(Value::as_array).map(|a| a.iter().filter_map(|m| m.get("id")?.as_str().map(String::from)).collect()).unwrap_or_default())
}

const SCHEMA: &str = r#"{"type":"object","properties":{"albums":{"type":"array","items":{"type":"object","properties":{"suggested":{"type":"string"},"name":{"type":"string"},"keep":{"type":"boolean"}},"required":["suggested","name","keep"]}}},"required":["albums"]}"#;

/// Asks the model to name the suggested albums and say which to keep. Unknown or missing answers keep the app's
/// own name, so a weak model can only make the list better, never lose an album.
pub fn name_albums(url: &str, model: &str, plan: &[Planned]) -> Result<Vec<Named>, String> {
    let facts: Vec<Value> = plan
        .iter()
        .map(|p| json!({ "suggested": p.suggestion.name, "kind": p.suggestion.kind, "first_day": p.suggestion.first, "last_day": p.suggestion.last, "photos": p.suggestion.ids.len() }))
        .collect();
    let schema: Value = serde_json::from_str(SCHEMA).map_err(|e| e.to_string())?;
    let body = json!({
        "model": model,
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": "You name photo albums the way Apple Photos names its Memories: short, warm, specific (a place and a time), never more than six words. Keep an album unless it is clearly not worth one. Answer only with JSON matching the schema, one entry per suggested album, its `suggested` field copied exactly." },
            { "role": "user", "content": json!({ "albums": facts }).to_string() }
        ],
        "response_format": { "type": "json_schema", "json_schema": { "name": "albums", "schema": schema } }
    });
    let v: Value = agent()
        .post(&format!("{}/v1/chat/completions", base(url)))
        .send_json(body)
        .map_err(|e| format!("The local model didn't answer ({e})."))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let text = v.pointer("/choices/0/message/content").and_then(Value::as_str).ok_or("The local model sent no answer.")?;
    // Some models wrap the JSON in a code fence or add words around it.
    let json_text = text.find('{').and_then(|a| text.rfind('}').map(|b| &text[a..=b])).unwrap_or(text);
    #[derive(Deserialize)]
    struct Answer {
        albums: Vec<Named>,
    }
    let answer: Answer = serde_json::from_str(json_text).map_err(|e| format!("The local model's answer wasn't the JSON asked for ({e})."))?;
    Ok(plan
        .iter()
        .map(|p| {
            let s = &p.suggestion.name;
            answer
                .albums
                .iter()
                .find(|n| &n.suggested == s)
                .filter(|n| !n.name.trim().is_empty() && n.name.chars().count() <= 60)
                .cloned()
                .unwrap_or(Named { suggested: s.clone(), name: s.clone(), keep: true })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::albums::{Kind, Suggestion};
    use std::io::{Read, Write};

    fn planned(name: &str) -> Planned {
        let d = chrono::NaiveDate::from_ymd_opt(2024, 5, 2).unwrap();
        Planned { suggestion: Suggestion { kind: Kind::Trip, name: name.into(), ids: vec!["a".into(), "b".into()], first: d, last: d }, existing: None, new_photos: 2 }
    }

    /// A one-request stand-in for a local model server: answers with `reply` and hands back what it was sent.
    fn fake_server(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = vec![0u8; 1 << 16];
            let mut got = Vec::new();
            loop {
                let n = c.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len: usize = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let body = reply.as_bytes();
            write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
            c.write_all(body).unwrap();
            String::from_utf8_lossy(&got).to_string()
        });
        (url, h)
    }

    #[test]
    fn the_model_names_the_albums_and_a_weak_answer_keeps_ours() {
        let content = r#"Here you go: {"albums":[{"suggested":"Lisbon, May 2024","name":"Spring in Lisbon","keep":true},{"suggested":"3 Aug 2019, San José","name":"","keep":true}]}"#;
        let reply: &'static str = Box::leak(json!({ "choices": [{ "message": { "role": "assistant", "content": content } }] }).to_string().into_boxed_str());
        let (url, h) = fake_server(reply);
        let named = name_albums(&url, "llama3.2", &[planned("Lisbon, May 2024"), planned("3 Aug 2019, San José"), planned("Not answered")]).unwrap();
        assert_eq!(named[0], Named { suggested: "Lisbon, May 2024".into(), name: "Spring in Lisbon".into(), keep: true });
        assert_eq!(named[1].name, "3 Aug 2019, San José", "an empty name keeps ours");
        assert_eq!(named[2].name, "Not answered", "a missing answer keeps ours");
        let sent = h.join().unwrap();
        assert!(sent.starts_with("POST /v1/chat/completions"));
        assert!(sent.contains("\"model\":\"llama3.2\"") && sent.contains("json_schema"));
        assert!(!sent.contains("\"ids\""), "photo ids stay on this machine");
    }

    #[test]
    fn models_are_listed_and_a_silent_address_says_so() {
        let (url, _h) = fake_server(r#"{"object":"list","data":[{"id":"llama3.2"},{"id":"qwen2.5vl"}]}"#);
        assert_eq!(models(&url).unwrap(), ["llama3.2", "qwen2.5vl"]);
        assert!(models("http://127.0.0.1:9").unwrap_err().starts_with("No local model server answered"));
    }
}
