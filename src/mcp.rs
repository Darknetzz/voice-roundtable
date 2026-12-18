//! A small MCP client over streamable HTTP, for the seats whose replies come from `api.rs`:
//! the CLIs bring a client of their own. It lists and calls tools and does nothing else.

use crate::api::{agent, plain};
use crate::config::Mcp;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;

/// The version of the protocol asked for; the server may answer with an older one.
const PROTOCOL: &str = "2025-06-18";
/// The most of a tool's answer a model is given, in characters.
const MAX_RESULT_CHARS: usize = 20_000;

/// One server, for the length of one reply.
pub struct Session {
    agent: ureq::Agent,
    server: Mcp,
    /// What the server calls this session, once it has said.
    id: Option<String>,
    protocol: String,
    sent: u64,
}

/// A tool as the server describes it.
#[derive(Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// JSON Schema of its arguments.
    pub schema: Value,
}

impl Session {
    /// Greets the server. Every request gives up after `limit`.
    pub fn open(server: &Mcp, limit: Duration) -> Result<Session> {
        let (agent, server) = (agent(limit), server.clone());
        let mut session = Session { agent, server, id: None, protocol: String::new(), sent: 0 };
        let hello = json!({
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": { "name": "voice-roundtable", "version": env!("CARGO_PKG_VERSION") },
        });
        let greeted = session.ask("initialize", hello)?;
        session.protocol = greeted["protocolVersion"].as_str().unwrap_or(PROTOCOL).to_string();
        session.post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(session)
    }

    /// The server's tools that `connectors.toml` lists for it, and no others.
    pub fn tools(&mut self) -> Result<Vec<Tool>> {
        let allowed = self.server.tools.clone();
        self.list(Some(&allowed))
    }

    /// Every tool the server has, listed for it or not: for picking in the settings which are.
    /// None of them can be called unless it is listed.
    pub fn offered(&mut self) -> Result<Vec<Tool>> {
        self.list(None)
    }

    fn list(&mut self, allowed: Option<&[String]>) -> Result<Vec<Tool>> {
        let (mut tools, mut cursor) = (Vec::new(), None::<String>);
        // A server may hand its tools out a page at a time.
        for _ in 0..20 {
            let page = self.ask("tools/list", cursor.map_or(json!({}), |cursor| json!({ "cursor": cursor })))?;
            tools.extend(listed(&page, allowed));
            cursor = page["nextCursor"].as_str().map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }

    /// Calls a tool and returns what it answered, as text for the model. A tool that reports
    /// an error has answered too: only a call that could not be made is an `Err`.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Result<String> {
        anyhow::ensure!(self.server.tools.iter().any(|listed| listed == tool), "{tool} is not a listed tool");
        let result = self.ask("tools/call", json!({ "name": tool, "arguments": arguments }))?;
        // A tool that reports an error has failed, even though the request went through.
        anyhow::ensure!(!result["isError"].as_bool().unwrap_or(false), "{}", text_of(&result));
        Ok(text_of(&result))
    }

    /// Sends a request and waits for its result.
    fn ask(&mut self, method: &str, params: Value) -> Result<Value> {
        self.sent += 1;
        let id = self.sent;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let (kind, text) = self.post(&request).with_context(|| format!("{} {method}", self.server.name))?;
        answer(&kind, &text, id).with_context(|| format!("{} {method}", self.server.name))
    }

    /// Posts one message. Returns the content type and the body of what came back.
    fn post(&mut self, message: &Value) -> Result<(String, String)> {
        let mut request = self
            .agent
            .post(&self.server.url)
            .header("Accept", "application/json, text/event-stream")
            .header("User-Agent", concat!("voice-roundtable/", env!("CARGO_PKG_VERSION")));
        if !self.protocol.is_empty() {
            request = request.header("MCP-Protocol-Version", &self.protocol);
        }
        if let Some(id) = &self.id {
            request = request.header("Mcp-Session-Id", id);
        }
        for (name, value) in &self.server.headers {
            request = request.header(name, value);
        }
        let mut response = request.send_json(message).map_err(plain)?;
        let status = response.status().as_u16();
        let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
        if let Some(id) = header("mcp-session-id") {
            self.id = Some(id);
        }
        let kind = header("content-type").unwrap_or_default();
        let text = response.body_mut().read_to_string().map_err(plain)?;
        if !(200..300).contains(&status) {
            let why: String = text.trim().chars().take(200).collect();
            bail!("the server said {status}: {why}");
        }
        Ok((kind, text))
    }
}

/// The result of request `id` in what a server sent back: one JSON message, or a stream of
/// events with one message each.
fn answer(kind: &str, text: &str, id: u64) -> Result<Value> {
    let messages: Vec<Value> = if kind.starts_with("text/event-stream") {
        let events = text.replace("\r\n", "\n");
        let data = |event: &str| -> String {
            let lines = event.lines().filter_map(|line| line.strip_prefix("data:"));
            lines.map(|line| line.strip_prefix(' ').unwrap_or(line)).collect::<Vec<_>>().join("\n")
        };
        events.split("\n\n").filter_map(|event| serde_json::from_str(&data(event)).ok()).collect()
    } else {
        serde_json::from_str(text).into_iter().collect()
    };
    let message = messages.into_iter().find(|message| message["id"] == id).context("no answer came back")?;
    if let Some(error) = message.get("error") {
        let why: String = error["message"].as_str().unwrap_or("no reason given").chars().take(300).collect();
        bail!("{why}");
    }
    Ok(message["result"].clone())
}

/// The tools of a `tools/list` result that are among `allowed`, or all of them without it.
fn listed(result: &Value, allowed: Option<&[String]>) -> Vec<Tool> {
    let tools = result["tools"].as_array().map(Vec::as_slice).unwrap_or_default();
    let tool = |tool: &Value| {
        let name = tool["name"].as_str()?.to_string();
        let schema = match &tool["inputSchema"] {
            schema @ Value::Object(_) => schema.clone(),
            _ => json!({ "type": "object", "properties": {} }),
        };
        let description = tool["description"].as_str().unwrap_or("").to_string();
        allowed.is_none_or(|allowed| allowed.contains(&name)).then_some(Tool { name, description, schema })
    };
    tools.iter().filter_map(tool).collect()
}

/// A `tools/call` result as text: its text parts, or without any, its structured content.
fn text_of(result: &Value) -> String {
    let parts = result["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut text = parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n");
    if text.is_empty() && !result["structuredContent"].is_null() {
        text = result["structuredContent"].to_string();
    }
    if text.chars().count() > MAX_RESULT_CHARS {
        text = text.chars().take(MAX_RESULT_CHARS).collect::<String>() + "\n[cut short]";
    }
    text
}

/// What asking a connector's server for its tools found.
#[derive(Serialize, Default)]
pub struct Probed {
    /// Every tool the server has, with what it says of it. Empty if nobody reached it.
    pub tools: Vec<(String, String)>,
    /// Each seat's or agent's table (empty for a connector with none), and why the server
    /// could not be asked with its headers, if it could not.
    pub tables: Vec<(String, Option<String>)>,
}

/// Ask a connector's server for all its tools, with the headers of each of its tables in turn.
/// Each request may take as long as `limit`.
pub fn probe(tables: Vec<(String, Mcp)>, limit: Duration) -> Probed {
    let mut probed = Probed::default();
    for (table, mcp) in tables {
        match mcp.expanded().and_then(|mcp| Session::open(&mcp, limit)?.offered()) {
            Ok(tools) => {
                if probed.tools.is_empty() {
                    probed.tools = tools.into_iter().map(|tool| (tool.name, tool.description)).collect();
                }
                probed.tables.push((table, None));
            }
            Err(e) => probed.tables.push((table, Some(format!("{e:#}")))),
        }
    }
    probed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_found_as_json_or_in_a_stream() {
        let plain = r#"{"jsonrpc":"2.0","id":2,"result":{"ok":true}}"#;
        assert_eq!(answer("application/json; charset=utf-8", plain, 2).unwrap(), json!({ "ok": true }));
        assert!(answer("application/json", plain, 3).is_err());
        let stream = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\r\n\r\n\
                      id: 7\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\n\
                      data: \"result\":{\"ok\":true}}\n\n";
        assert_eq!(answer("text/event-stream", stream, 2).unwrap(), json!({ "ok": true }));
        let refused = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"Unknown tool"}}"#;
        assert_eq!(format!("{:#}", answer("application/json", refused, 1).unwrap_err()), "Unknown tool");
    }

    #[test]
    fn only_listed_tools_are_offered() {
        let result = json!({ "tools": [
            { "name": "make_move", "description": "Move.", "inputSchema": { "type": "object" } },
            { "name": "delete_everything" },
            { "name": "get_board" },
        ] });
        let allowed = ["get_board".to_string(), "make_move".to_string(), "absent".to_string()];
        let tools = listed(&result, Some(&allowed));
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(names, ["make_move", "get_board"]);
        assert_eq!(tools[1].schema, json!({ "type": "object", "properties": {} }));
        // For the settings, where the listed ones are picked, all of them.
        assert_eq!(listed(&result, None).len(), 3);
    }

    #[test]
    fn a_tools_answer_becomes_text() {
        let said = json!({ "content": [{ "type": "text", "text": "e2e4" }, { "type": "image" }, { "type": "text", "text": "ok" }] });
        assert_eq!(text_of(&said), "e2e4\nok");
        let failed = json!({ "content": [{ "type": "text", "text": "Not your turn" }], "isError": true });
        assert_eq!(text_of(&failed), "Not your turn");
        assert_eq!(text_of(&json!({ "content": [], "structuredContent": { "n": 1 } })), r#"{"n":1}"#);
        let long = json!({ "content": [{ "type": "text", "text": "x".repeat(MAX_RESULT_CHARS + 5) }] });
        assert!(text_of(&long).ends_with("x\n[cut short]"));
    }
}
