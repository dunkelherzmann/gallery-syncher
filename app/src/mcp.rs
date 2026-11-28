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
}
