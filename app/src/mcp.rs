//! The app's MCP server (SPECIFICATION section 7): automatic albums for an AI app that speaks the Model Context
//! Protocol (Claude Code, Claude Desktop, Codex, Gemini CLI, LM Studio…), over stdin and stdout, one JSON-RPC message
//! per line. The AI app judges and names; this server only reads the current Immich server and makes the albums the
//! AI app asks for, each marked "Made by Gallery Syncher".
//!
//! Set up in Claude Code: `claude mcp add gallery-syncher -e GALLERY_SYNCHER_PASSWORD=… -- gallery-syncher mcp`
//! (the Administrator Password opens the saved servers; nothing else is asked for).

use gs_core::albums;
use gs_core::state::State;
use gs_core::store::DataDir;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOL: &str = "2025-06-18";

fn tools() -> Value {
    json!([
        {
            "name": "suggest_albums",
            "description": "The automatic albums the photos on the user's Immich server suggest: trips (runs of days away from home) and events (busy days at home), found from capture time and place. Each has a name, kind, first and last day, how many photos, and whether an album the app made before would get new photos. Nothing is changed.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "create_albums",
            "description": "Makes the named suggested albums on the Immich server (or adds the new photos to ones made before), each marked \"Made by Gallery Syncher\". Albums the user made are never touched. Use names exactly as suggest_albums gives them; an optional new name per album renames it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "names": { "type": "array", "items": { "type": "string" }, "description": "Suggested album names to make." },
                    "rename": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Optional: suggested name → the name to give the album instead." }
                },
                "required": ["names"],
                "additionalProperties": false
            }
        },
        {
            "name": "skip_album",
            "description": "Stops suggesting an album (the user doesn't want it).",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"], "additionalProperties": false }
        }
    ])
}

/// Runs one tool. Errors come back as text the AI app can show the user.
fn call(data: &DataDir, name: &str, args: &Value) -> Result<Value, String> {
    let server = crate::cli::current_server(data).map_err(|f| f.0)?;
    let mut state = State::load(&data.state())?;
    let plan = albums::plan(&server, &state)?;
    match name {
        "suggest_albums" => Ok(json!(plan
            .iter()
            .map(|p| json!({
                "name": p.suggestion.name,
                "kind": p.suggestion.kind,
                "first_day": p.suggestion.first,
                "last_day": p.suggestion.last,
                "photos": p.suggestion.ids.len(),
                "new_photos": p.new_photos,
                "made_before": p.existing.is_some(),
            }))
            .collect::<Vec<_>>())),
        "create_albums" => {
            let names: Vec<String> = args.get("names").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
            let mut chosen = Vec::new();
            for n in &names {
                let mut p = plan.iter().find(|p| &p.suggestion.name == n).cloned().ok_or_else(|| format!("\"{n}\" isn't among the suggestions; call suggest_albums for their names."))?;
                if let Some(new) = args.pointer(&format!("/rename/{}", n.replace('~', "~0").replace('/', "~1"))).and_then(Value::as_str) {
                    p.suggestion.name = new.trim().to_string();
                }
                chosen.push(p);
            }
            let ids = albums::create(&server, &chosen)?;
            Ok(json!({ "made": chosen.iter().map(|p| &p.suggestion.name).collect::<Vec<_>>(), "album_ids": ids }))
        }
        "skip_album" => {
            let n = args.get("name").and_then(Value::as_str).ok_or("skip_album needs a name.")?;
            state.decline(&format!("immich:{}", server.api), n);
            state.save()?;
            Ok(json!({ "skipped": n }))
        }
        other => Err(format!("There is no tool named \"{other}\".")),
    }
}

/// Answers one JSON-RPC message; `None` for a notification (no answer).
pub fn answer(data: &DataDir, msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or_default();
    let result = match method {
        "initialize" => json!({
            "protocolVersion": PROTOCOL,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "gallery-syncher", "version": crate::VERSION },
            "instructions": "Suggest automatic albums for the user's Immich server, then make the ones the user wants. Start with suggest_albums."
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(data, name, &args) {
                Ok(v) => json!({ "content": [{ "type": "text", "text": v.to_string() }], "structuredContent": { "result": v } }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            }
        }
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Unknown method {method}") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Serves until stdin closes.
pub fn serve(data: &DataDir) -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => answer(data, &msg),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(r) = reply {
            writeln!(out, "{r}").map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Serves MCP's Streamable HTTP on 127.0.0.1 only, at `/mcp`, for AI apps that want an address. Every request
/// must carry `Authorization: Bearer <token>`; anything else is refused. Answers are plain JSON (no event stream).
pub fn serve_http(data: &DataDir, port: u16, token: &str) -> Result<(), String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("Can't listen on 127.0.0.1:{port}: {e}"))?;
    eprintln!("MCP at http://127.0.0.1:{}/mcp", listener.local_addr().map(|a| a.port()).unwrap_or(port));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = handle_http(data, token, &mut stream);
    }
    Ok(())
}

/// One HTTP request: reads it, checks the token, answers.
pub fn handle_http(data: &DataDir, token: &str, stream: &mut (impl std::io::Read + Write)) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let (head, body) = loop {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf).to_string();
        if let Some(end) = text.find("\r\n\r\n") {
            let len: usize = text[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
            if buf.len() >= end + 4 + len {
                break (text[..end].to_string(), String::from_utf8_lossy(&buf[end + 4..end + 4 + len]).to_string());
            }
        }
        if buf.len() > 4 << 20 {
            return respond(stream, 413, "");
        }
    };
    let first = head.lines().next().unwrap_or_default();
    let header = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    if !first.starts_with("POST /mcp ") {
        return respond(stream, 404, "");
    }
    if header("authorization").as_deref() != Some(&format!("Bearer {token}")) {
        return respond(stream, 401, r#"{"error":"A token is needed: Authorization: Bearer <token>."}"#);
    }
    match serde_json::from_str::<Value>(&body) {
        Ok(msg) => match answer(data, &msg) {
            Some(reply) => respond(stream, 200, &reply.to_string()),
            None => respond(stream, 202, ""),
        },
        Err(e) => respond(stream, 400, &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } }).to_string()),
    }
}

fn respond(stream: &mut impl Write, code: u16, body: &str) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Payload Too Large",
    };
    write!(stream, "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

/// A fresh token for the address: 32 random bytes as hex.
pub fn new_token() -> String {
    let mut b = [0u8; 32];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_speaks_the_handshake_and_lists_its_tools() {
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().into() };
        let init = answer(&data, &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).unwrap();
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL);
        assert!(answer(&data, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none(), "no answer to a notification");
        let list = answer(&data, &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["suggest_albums", "create_albums", "skip_album"]);
        // Not signed in: the tool answers with the reason, as an error the AI app shows.
        let call = answer(&data, &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "suggest_albums", "arguments": {} } })).unwrap();
        assert_eq!(call["result"]["isError"], true);
        assert!(call["result"]["content"][0]["text"].as_str().unwrap().contains("Not signed in"));
        let bad = answer(&data, &json!({ "jsonrpc": "2.0", "id": 4, "method": "nope" })).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
    }

    /// A request as bytes, its answer as text.
    fn http(data: &DataDir, token: &str, request: String) -> String {
        struct Pipe(std::io::Cursor<Vec<u8>>, Vec<u8>);
        impl std::io::Read for Pipe {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                self.0.read(b)
            }
        }
        impl Write for Pipe {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.1.write(b)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut p = Pipe(std::io::Cursor::new(request.into_bytes()), Vec::new());
        handle_http(data, token, &mut p).unwrap();
        String::from_utf8(p.1).unwrap()
    }

    #[test]
    fn the_address_answers_only_with_the_token() {
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().into() };
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let req = |auth: &str| format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        let ok = http(&data, "secret", req("Authorization: Bearer secret\r\n"));
        assert!(ok.starts_with("HTTP/1.1 200") && ok.contains("suggest_albums"), "{ok}");
        assert!(http(&data, "secret", req("Authorization: Bearer wrong\r\n")).starts_with("HTTP/1.1 401"));
        assert!(http(&data, "secret", req("")).starts_with("HTTP/1.1 401"));
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let r = http(&data, "secret", format!("POST /mcp HTTP/1.1\r\nAuthorization: Bearer secret\r\nContent-Length: {}\r\n\r\n{note}", note.len()));
        assert!(r.starts_with("HTTP/1.1 202"));
        assert!(http(&data, "secret", "GET / HTTP/1.1\r\n\r\n".into()).starts_with("HTTP/1.1 404"));
        assert_eq!(new_token().len(), 64);
        assert_ne!(new_token(), new_token());
    }
}
