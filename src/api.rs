//! Replies from a server that speaks OpenAI's chat completions: Gemini, DeepSeek, or whatever
//! `providers.toml` points a seat at. No process is started; the key travels in a header.

use crate::backend::{Backend, TOOL_TIMEOUT};
use crate::config::{Mcp, Provider};
use crate::mcp::Session;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The most times a model may go to its tools in one reply.
const ROUNDS: usize = 8;

/// A model reached with one request per reply, and one more for each time it uses its tools.
#[derive(Clone)]
pub struct Api {
    provider: Provider,
    model: String,
    timeout: Duration,
    /// The MCP servers this model may use. Empty means plain conversation.
    connectors: Vec<Mcp>,
}

impl Api {
    /// The server for one seat: its model, or without one the provider's.
    pub fn new(provider: Provider, model: &str, timeout_secs: u64, connectors: Vec<Mcp>) -> Result<Api> {
        let model = if model.trim().is_empty() { provider.model.trim() } else { model.trim() }.to_string();
        anyhow::ensure!(!model.is_empty(), "no model: set one for the seat or in providers.toml");
        anyhow::ensure!(provider.url.starts_with("http"), "its url in providers.toml is not a web address");
        // A server that cannot take tools is never offered any.
        let connectors = if provider.tools { connectors } else { Vec::new() };
        Ok(Api { provider, model, timeout: Duration::from_secs(timeout_secs.max(5)), connectors })
    }

    /// Names of the MCP servers this model may use.
    pub fn connectors(&self) -> Vec<String> {
        self.connectors.iter().map(|c| c.name.clone()).collect()
    }

    fn limit(&self) -> Duration {
        if self.connectors.is_empty() { self.timeout } else { self.timeout.max(TOOL_TIMEOUT) }
    }

    /// One request to the model: what it is sent, and its message back.
    fn ask(&self, agent: &ureq::Agent, messages: &[Value], tools: &[Value]) -> Result<Value> {
        let url = format!("{}/chat/completions", self.provider.url.trim_end_matches('/'));
        let mut request = agent.post(&url);
        if !self.provider.key.is_empty() {
            request = request.header("Authorization", format!("Bearer {}", self.provider.key));
        }
        for (name, value) in &self.provider.headers {
            request = request.header(name, value);
        }
        let mut response = request.send_json(body(&self.model, messages, tools)).map_err(plain)?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().map_err(plain)?;
        message(status, &text)
    }

    /// Asks the model, and runs the tools it asks for until it answers in words. `stop` is
    /// set once nobody waits for the reply: no tool is called after that.
    fn converse(&self, system: &str, transcript: &str, stop: &AtomicBool) -> Result<String> {
        let agent = agent(self.limit());
        let mut messages = vec![
            json!({ "role": "system", "content": system }),
            json!({ "role": "user", "content": format!("Call transcript so far:\n{transcript}\n") }),
        ];
        // Each tool is offered as `server__tool`, and found again by that name.
        let (mut sessions, mut tools, mut offered) = (Vec::new(), Vec::new(), Vec::new());
        for server in &self.connectors {
            let mut session = Session::open(server, self.limit())?;
            for tool in session.tools()? {
                let name = format!("{}__{}", server.name, tool.name);
                tools.push(function(&name, &tool.description, tool.schema));
                offered.push((name, sessions.len(), tool.name));
            }
            sessions.push(session);
        }
        for _ in 0..=ROUNDS {
            let message = self.ask(&agent, &messages, &tools)?;
            let calls = calls(&message);
            if calls.is_empty() {
                return said(&message);
            }
            // The whole message goes back, with whatever the server wants to see again.
            messages.push(message);
            for (id, name, arguments) in calls {
                anyhow::ensure!(!stop.load(Ordering::Relaxed), "cancelled");
                let answer = match offered.iter().find(|(offered, ..)| *offered == name) {
                    Some((_, session, tool)) => sessions[*session].call(tool, arguments),
                    None => Err(anyhow::anyhow!("there is no tool {name}")),
                };
                let answer = answer.unwrap_or_else(|e| format!("Error: {e:#}"));
                messages.push(json!({ "role": "tool", "tool_call_id": id, "content": answer }));
            }
        }
        bail!("kept using tools without answering")
    }
}

impl Backend for Api {
    fn reply(&self, system: &str, transcript: &str, cancel: &AtomicBool) -> Result<String> {
        // The request blocks, so it runs beside this thread, which watches the clock and `cancel`.
        let (done, result) = mpsc::channel();
        let (api, system, transcript) = (self.clone(), system.to_string(), transcript.to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || done.send(api.converse(&system, &transcript, &stopped)));
        let started = Instant::now();
        let result = loop {
            match result.recv_timeout(Duration::from_millis(20)) {
                Ok(reply) => break reply,
                Err(mpsc::RecvTimeoutError::Disconnected) => break Err(anyhow::anyhow!("the request was dropped")),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if cancel.load(Ordering::Relaxed) {
                break Err(anyhow::anyhow!("cancelled"));
            }
            if started.elapsed() > self.limit() {
                break Err(anyhow::anyhow!("timed out"));
            }
        };
        stop.store(true, Ordering::Relaxed);
        result
    }
}

/// A client that gives up after `limit` and hands back error pages to be read.
pub(crate) fn agent(limit: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(limit)).http_status_as_error(false).build().into()
}

/// An error without the address or headers of the request in it.
pub(crate) fn plain(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::Timeout(_) => anyhow::anyhow!("timed out"),
        ureq::Error::Io(e) => anyhow::anyhow!("no connection: {e}"),
        ureq::Error::HostNotFound => anyhow::anyhow!("the server was not found"),
        other => anyhow::anyhow!("the request failed: {other}"),
    }
}

fn body(model: &str, messages: &[Value], tools: &[Value]) -> Value {
    let mut body = json!({ "model": model, "messages": messages });
    if !tools.is_empty() {
        body["tools"] = tools.into();
    }
    body
}

/// A tool as the model is offered it.
fn function(name: &str, description: &str, schema: Value) -> Value {
    json!({ "type": "function", "function": { "name": name, "description": description, "parameters": schema } })
}

/// The tools a message asks for: each call's id, the tool's name and its arguments.
fn calls(message: &Value) -> Vec<(String, String, Value)> {
    let calls = message["tool_calls"].as_array().map(Vec::as_slice).unwrap_or_default();
    let call = |call: &Value| {
        let function = &call["function"];
        // The arguments come as JSON in a string; a model that sends none means none.
        let arguments = function["arguments"].as_str().and_then(|text| serde_json::from_str(text).ok());
        let arguments = arguments.filter(Value::is_object).unwrap_or_else(|| json!({}));
        (call["id"].as_str().unwrap_or("").to_string(), function["name"].as_str().unwrap_or("").to_string(), arguments)
    };
    calls.iter().map(call).collect()
}

/// The model's message in a server's answer, or what the server said was wrong.
fn message(status: u16, text: &str) -> Result<Value> {
    let answer: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    // Gemini wraps its errors in a list.
    let error = [&answer["error"], &answer[0]["error"]].into_iter().find(|e| !e.is_null());
    if let Some(error) = error {
        let why = error["message"].as_str().or(error.as_str()).unwrap_or("no reason given");
        let why: String = why.chars().take(300).collect();
        bail!("the server said {status}: {why}");
    }
    if !(200..300).contains(&status) {
        bail!("the server said {status}");
    }
    let message = answer["choices"][0]["message"].clone();
    anyhow::ensure!(message.is_object(), "the server's answer had no message in it");
    Ok(message)
}

/// What a message says.
fn said(message: &Value) -> Result<String> {
    let text = message["content"].as_str().unwrap_or("").trim();
    anyhow::ensure!(!text.is_empty(), "the model said nothing");
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_is_the_first_choices_message() {
        let answer = r#"{"choices":[{"message":{"role":"assistant","content":" Hi Kriss. @kriss "}}]}"#;
        assert_eq!(said(&message(200, answer).unwrap()).unwrap(), "Hi Kriss. @kriss");
        assert!(said(&message(200, r#"{"choices":[{"message":{"content":null}}]}"#).unwrap()).is_err());
        assert!(message(200, "{}").is_err());
    }

    #[test]
    fn a_message_may_ask_for_tools() {
        let asks = json!({ "role": "assistant", "content": null, "tool_calls": [
            { "id": "a", "type": "function", "function": { "name": "chess__make_move", "arguments": "{\"move\":\"e2e4\"}" } },
            { "id": "b", "type": "function", "function": { "name": "chess__get_board", "arguments": "" } },
        ] });
        let found = calls(&asks);
        assert_eq!(found[0], ("a".to_string(), "chess__make_move".to_string(), json!({ "move": "e2e4" })));
        assert_eq!(found[1], ("b".to_string(), "chess__get_board".to_string(), json!({})));
        assert!(calls(&json!({ "role": "assistant", "content": "Hi." })).is_empty());
        assert!(body("m", &[], &[]).get("tools").is_none());
        assert_eq!(body("m", &[], &[function("a__b", "", json!({}))])["tools"][0]["function"]["name"], "a__b");
    }

    #[test]
    fn a_servers_error_is_passed_on() {
        let told = |status, text| format!("{:#}", message(status, text).unwrap_err());
        assert_eq!(told(401, r#"{"error":{"message":"Bad key"}}"#), "the server said 401: Bad key");
        assert_eq!(told(400, r#"[{"error":{"message":"No such model"}}]"#), "the server said 400: No such model");
        assert_eq!(told(502, "<html>Bad gateway</html>"), "the server said 502");
    }

    #[test]
    fn a_server_that_cannot_take_tools_is_offered_none() {
        let mcp = || Mcp {
            name: "chess".into(),
            url: "https://x.example/mcp".into(),
            tools: vec![],
            headers: Default::default(),
        };
        let able: Provider = toml::from_str("url = \"https://x.example/v1\"\nmodel = \"m\"").unwrap();
        assert_eq!(Api::new(able.clone(), "", 60, vec![mcp()]).unwrap().connectors(), ["chess"]);
        let unable = Provider { tools: false, ..able };
        assert!(Api::new(unable, "", 60, vec![mcp()]).unwrap().connectors().is_empty());
    }

    #[test]
    fn a_seat_without_a_model_uses_the_providers() {
        let provider: Provider = toml::from_str("url = \"https://x.example/v1\"\nmodel = \"big\"").unwrap();
        assert_eq!(Api::new(provider.clone(), " ", 60, vec![]).unwrap().model, "big");
        assert_eq!(Api::new(provider.clone(), "small", 60, vec![]).unwrap().model, "small");
        let none = Provider { model: String::new(), ..provider };
        assert!(Api::new(none, "", 60, vec![]).is_err());
    }
}
