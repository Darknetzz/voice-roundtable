//! Replies from a server that speaks OpenAI's chat completions: Gemini, DeepSeek, or whatever
//! `providers.toml` points a seat at. No process is started; the key travels in a header.

use crate::backend::{Backend, TOOL_TIMEOUT};
use crate::config::{Mcp, Provider};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A model reached with one request per reply.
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
    fn ask(&self, agent: &ureq::Agent, messages: &[Value]) -> Result<Value> {
        let url = format!("{}/chat/completions", self.provider.url.trim_end_matches('/'));
        let mut request = agent.post(&url);
        if !self.provider.key.is_empty() {
            request = request.header("Authorization", format!("Bearer {}", self.provider.key));
        }
        for (name, value) in &self.provider.headers {
            request = request.header(name, value);
        }
        let mut response = request.send_json(body(&self.model, messages)).map_err(plain)?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().map_err(plain)?;
        message(status, &text)
    }

    fn converse(&self, system: &str, transcript: &str) -> Result<String> {
        let agent = agent(self.limit());
        let messages = vec![
            json!({ "role": "system", "content": system }),
            json!({ "role": "user", "content": format!("Call transcript so far:\n{transcript}\n") }),
        ];
        let message = self.ask(&agent, &messages)?;
        said(&message)
    }
}

impl Backend for Api {
    fn reply(&self, system: &str, transcript: &str, cancel: &AtomicBool) -> Result<String> {
        // The request blocks, so it runs beside this thread, which watches the clock and `cancel`.
        let (done, result) = mpsc::channel();
        let (api, system, transcript) = (self.clone(), system.to_string(), transcript.to_string());
        std::thread::spawn(move || done.send(api.converse(&system, &transcript)));
        let started = Instant::now();
        loop {
            match result.recv_timeout(Duration::from_millis(20)) {
                Ok(reply) => return reply,
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("the request was dropped"),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            if started.elapsed() > self.limit() {
                bail!("timed out");
            }
        }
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

fn body(model: &str, messages: &[Value]) -> Value {
    json!({ "model": model, "messages": messages })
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
    fn a_servers_error_is_passed_on() {
        let told = |status, text| format!("{:#}", message(status, text).unwrap_err());
        assert_eq!(told(401, r#"{"error":{"message":"Bad key"}}"#), "the server said 401: Bad key");
        assert_eq!(told(400, r#"[{"error":{"message":"No such model"}}]"#), "the server said 400: No such model");
        assert_eq!(told(502, "<html>Bad gateway</html>"), "the server said 502");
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
