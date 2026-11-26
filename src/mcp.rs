//! MCP over stdio: one JSON-RPC message per line in, one per line out. Calls run one at a time,
//! because input events and accessibility APIs are happiest on one thread.

use std::io::{BufRead, Write};

use base64_encode::encode as base64;
use serde_json::{Value, json};

use crate::platform::Platform;
use crate::tools::{Content, ToolResult, Toolbox};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn serve<P: Platform>(toolbox: &mut Toolbox<P>) {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let replies: Vec<Value> = match serde_json::from_str::<Value>(&line) {
            Err(_) => vec![json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})],
            Ok(Value::Array(batch)) => batch.iter().filter_map(|message| respond(toolbox, message)).collect(),
            Ok(message) => respond(toolbox, &message).into_iter().collect(),
        };
        for reply in replies {
            if writeln!(stdout, "{reply}").and_then(|_| stdout.flush()).is_err() {
                return;
            }
        }
    }
}

/// The reply to one message, or None for notifications and responses.
pub fn respond<P: Platform>(toolbox: &mut Toolbox<P>, message: &Value) -> Option<Value> {
    let method = message.get("method")?.as_str()?;
    let id = message.get("id").cloned();
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "observee", "title": "observee", "version": VERSION},
            "instructions": toolbox.instructions(),
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": toolbox.definitions().iter().map(|tool| tool.to_json()).collect::<Vec<_>>()}),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return error(id, -32602, "tools/call needs a tool name");
            };
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let result = P::scope(|| toolbox.call(name, &arguments));
            encode(&result)
        }
        _ => return error(id, -32601, &format!("Unknown method {method}")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id?, "result": result}))
}

pub fn encode(result: &ToolResult) -> Value {
    let content: Vec<Value> = result
        .content
        .iter()
        .map(|content| match content {
            Content::Text(text) => json!({"type": "text", "text": text}),
            Content::Image(shot) => json!({"type": "image", "data": base64(&shot.data), "mimeType": shot.mime_type()}),
        })
        .collect();
    json!({"content": content, "isError": result.is_error})
}

fn error(id: Option<Value>, code: i64, message: &str) -> Option<Value> {
    Some(json!({"jsonrpc": "2.0", "id": id?, "error": {"code": code, "message": message}}))
}

/// Standard base64, which is all MCP images need.
mod base64_encode {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            out.push(ALPHABET[(n >> 18) as usize & 63] as char);
            out.push(ALPHABET[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
            out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
        }
        out
    }

    #[cfg(test)]
    #[test]
    fn matches_rfc_4648_examples() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg==");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::{Fake, fixture};
    use crate::policy::Policy;
    use crate::util::temp_dir;

    fn toolbox() -> Toolbox<Fake> {
        let file =
            temp_dir().join(format!("test-mcp-refs-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        Toolbox::for_tests(fixture(), file, Policy { audit_log: false, ..Policy::default() })
    }

    #[test]
    fn initialize_echoes_the_protocol_version() {
        let reply = respond(&mut toolbox(), &json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}
        }))
        .unwrap();
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reply["result"]["serverInfo"]["name"], "observee");
        assert!(reply["result"]["instructions"].as_str().unwrap().contains("mod is ⌘"));
    }

    #[test]
    fn notifications_get_no_reply() {
        assert!(respond(&mut toolbox(), &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    }

    #[test]
    fn lists_tools_with_schemas() {
        let reply = respond(&mut toolbox(), &json!({"jsonrpc": "2.0", "id": "a", "method": "tools/list"})).unwrap();
        let tools = reply["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 12);
        let click = tools.iter().find(|tool| tool["name"] == "click").unwrap();
        assert_eq!(click["inputSchema"]["type"], "object");
        assert_eq!(click["annotations"]["readOnlyHint"], false);
    }

    #[test]
    fn tool_calls_return_text_and_images() {
        let reply = respond(
            &mut toolbox(),
            &json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "screenshot", "arguments": {}}
            }),
        )
        .unwrap();
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/jpeg");
        assert!(content[1]["data"].as_str().unwrap().starts_with("/9j/"));
    }

    #[test]
    fn unknown_tools_are_tool_errors_and_unknown_methods_are_protocol_errors() {
        let mut toolbox = toolbox();
        let reply = respond(
            &mut toolbox,
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "fly"}}),
        )
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let reply = respond(&mut toolbox, &json!({"jsonrpc": "2.0", "id": 4, "method": "resources/list"})).unwrap();
        assert_eq!(reply["error"]["code"], -32601);
    }
}
