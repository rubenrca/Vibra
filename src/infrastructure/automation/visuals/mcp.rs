//! MCP over stdio only. A client can discover and publish, never query the
//! window, read other agents' artifacts or send a prompt. No listener.
use super::{Format, MAX_BYTES, Publication, publish};
use crate::infrastructure::chat::visualize::authoring;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};

const MAX_LINE: usize = 6 * MAX_BYTES + 65536; // worst-case JSON character escapes
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn tools() -> Value {
    let label = json!({"type":"string","minLength":1,"maxLength":240});
    json!({"tools":[
        {
            "name":"vibra_visualize",
            "description":format!("{} Publish self-contained interactive HTML/CSS/JS under 1 MB. {} {}",
                authoring::WHEN, authoring::BOARD, authoring::INTERACTION),
            "inputSchema":{"type":"object","additionalProperties":false,
                "required":["html"],"properties":{
                    "title":label, "html":{"type":"string","minLength":1,"maxLength":MAX_BYTES}
                }}
        },
        {
            "name":"vibra_chart",
            "description":"Compare categories (bar, up to 80) or explore ordered samples (line, up to 512) in an interactive offline chart with series toggles, selection and a table. Each series needs a number for each label. Publish again to revise.",
            "inputSchema":{"type":"object","additionalProperties":false,
                "required":["title","type","labels","series"],"properties":{
                    "title":label, "unit":label, "type":{"type":"string","enum":["line","bar"]},
                    "labels":{"type":"array","minItems":1,"maxItems":512,"items":label},
                    "series":{"type":"array","minItems":1,"maxItems":6,"items":{
                        "type":"object","additionalProperties":false,"required":["name","values"],
                        "properties":{"name":label,"values":{"type":"array","minItems":1,"maxItems":512,"items":{"type":"number"}}}
                    }}
                }}
        }
    ]})
}

fn publication(name: &str, args: &Value) -> Result<Publication> {
    let object = args.as_object().context("Expected tool arguments.")?;
    if name == "vibra_chart" {
        return Publication::new(Format::Chart, None, &args.to_string());
    }
    ensure!(
        object
            .keys()
            .all(|s| matches!(s.as_str(), "title" | "html")),
        "Unexpected tool argument."
    );
    let title = object
        .get("title")
        .map(|v| v.as_str().context("Invalid title."))
        .transpose()?;
    Publication::new(
        Format::Html,
        title,
        args["html"].as_str().context("Missing HTML fragment.")?,
    )
}

#[derive(Default)]
enum Phase {
    #[default]
    Start,
    Initializing,
    Ready,
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn respond(
    phase: &mut Phase,
    msg: &Value,
    send: &impl Fn(Publication) -> Result<()>,
) -> Option<Value> {
    let method = msg["method"].as_str().unwrap_or("");
    let id = &msg["id"];
    let params = &msg["params"];
    if !msg.is_object() || msg["jsonrpc"] != "2.0" || method.is_empty() {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    if msg.get("id").is_none() {
        if method == "notifications/initialized" && matches!(phase, Phase::Initializing) {
            *phase = Phase::Ready;
        }
        return None;
    }
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Some(error(&Value::Null, -32600, "Invalid request ID"));
    }
    let result = match method {
        "initialize" if matches!(phase, Phase::Start) => {
            let Some(version) = params["protocolVersion"].as_str() else {
                return Some(error(id, -32602, "Missing protocol version"));
            };
            *phase = Phase::Initializing;
            json!({
                "protocolVersion":if VERSIONS.contains(&version) { version } else { VERSIONS[0] },
                "capabilities":{"tools":{}},
                "serverInfo":{"name":"vibra-visualize","version":env!("CARGO_PKG_VERSION")},
                "instructions":authoring::WHEN
            })
        }
        "ping" => json!({}),
        _ if !matches!(phase, Phase::Ready) => return Some(error(id, -32600, "Initialize first")),
        "tools/list" => tools(),
        "tools/call" => {
            let Some(name @ ("vibra_visualize" | "vibra_chart")) = params["name"].as_str() else {
                return Some(error(id, -32602, "Unknown tool"));
            };
            let result = publication(name, &params["arguments"]).and_then(send);
            let failed = result.is_err();
            let text = match result {
                Err(e) => e.to_string(),
                Ok(()) => "Published in Vibra. Submit a complete snapshot to update the canvas."
                    .to_owned(),
            };
            json!({"content":[{"type":"text","text":text}],"isError":failed})
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn serve(
    mut input: impl BufRead,
    mut output: impl Write,
    send: impl Fn(Publication) -> Result<()>,
) -> Result<()> {
    let mut phase = Phase::Start;
    let mut line = Vec::new();
    loop {
        line.clear();
        if input
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        ensure!(
            line.len() <= MAX_LINE,
            "MCP input exceeds the message limit."
        );
        let reply = match serde_json::from_slice(&line) {
            Ok(msg) => respond(&mut phase, &msg, &send),
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
}

pub(super) fn run() -> Result<()> {
    serve(io::stdin().lock(), io::stdout().lock(), publish)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::chat::visualize::Source;
    use std::cell::RefCell;

    #[test]
    fn negotiated_stdio_only_publishes_explicit_tools_in_a_ready_session() {
        let message =
            |id, method, params| json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let html = json!({"name":"vibra_visualize","arguments":{"html":"<p>Δ</p>"}});
        let requests = [
            message(1, "tools/call", html.clone()),
            message(2, "initialize", json!({"protocolVersion":"2025-06-18"})),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            message(3, "tools/list", json!({})),
            message(4, "tools/call", html),
            message(5, "tools/call", json!({"name":"vibra_chart","arguments":serde_json::from_str::<Value>(super::super::DEMO).unwrap()})),
            message(6, "tools/call", json!({"name":"vibra_chart","arguments":{}})),
            message(7, "tools/call", json!({"name":"vibra_visualize","arguments":{"html":"ok","path":"/tmp/x"}})),
            message(8, "tools/call", json!({"name":"send_input","arguments":{}})),
        ].map(|v|v.to_string()).join("\n");
        let sent = RefCell::new(Vec::new());
        let mut replies = Vec::new();
        serve(requests.as_bytes(), &mut replies, |p| {
            sent.borrow_mut().push(p.into_visual()?.source);
            Ok(())
        })
        .unwrap();
        let messages: Vec<Value> = std::str::from_utf8(&replies)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(messages.len(), 8);
        assert!(messages[0]["error"].is_object());
        assert_eq!(messages[1]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(messages[2]["result"]["tools"].as_array().unwrap().len(), 2);
        assert!(
            messages[3..5]
                .iter()
                .all(|msg| msg["result"]["isError"] == false)
        );
        assert!(
            messages[5..7]
                .iter()
                .all(|msg| msg["result"]["isError"] == true)
        );
        assert_eq!(messages[7]["error"]["code"], -32602);
        assert!(
            matches!(&sent.borrow()[..],[Source::Inline(html),Source::Chart(_)] if html.as_ref()=="<p>Δ</p>")
        );
    }
}
