//! Replies from a server: Gemini, DeepSeek, or whatever `providers.toml` points a seat at. Requests
//! are made in the form of OpenAI's chat completions; for a server that speaks another format
//! (`Provider::api`), `messages` and `responses` put them in it and read the answers. No process
//! is started; the key travels in a header.

mod messages;
mod responses;

use crate::attach::{self, Attachment, Kind};
use crate::backend::{Answer, Backend, Prompt, TOOL_TIMEOUT, Uses, base64, record};
use crate::config::{Format, Mcp, Provider, Tools};
use crate::mcp::Session;
use crate::project::{self, Reach};
use crate::turns::{Held, Part, Usage, Used};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// The most times a model may go to its tools in one reply.
const ROUNDS: usize = 8;

/// A model reached with one request per reply, and one more for each time it uses its tools.
#[derive(Clone)]
pub struct Api {
    provider: Provider,
    model: String,
    /// How much it thinks, sent the way its format has it; empty leaves it to the model.
    thinking: String,
    /// Its seat's agent is Ollama: only then is its model unloaded when the app closes.
    ollama: bool,
    timeout: Duration,
    /// The MCP servers this model may use. Empty, with nothing in `reach`, means plain conversation.
    connectors: Vec<Mcp>,
    /// What it may look at, with the tools of `project.rs`.
    reach: Reach,
}

impl Api {
    /// The server for one seat: its model, or without one the provider's.
    pub fn new(provider: Provider, model: &str, timeout_secs: u64, connectors: Vec<Mcp>) -> Result<Api> {
        let model = if model.trim().is_empty() { provider.model.trim() } else { model.trim() }.to_string();
        anyhow::ensure!(!model.is_empty(), "no model: pick one in its settings");
        anyhow::ensure!(provider.url.starts_with("http"), "its url in providers.toml is not a web address");
        // A server that cannot take tools is never offered any.
        let connectors = if provider.tools == Tools::None { Vec::new() } else { connectors };
        Ok(Api {
            provider,
            model,
            thinking: String::new(),
            ollama: false,
            timeout: Duration::from_secs(timeout_secs.max(5)),
            connectors,
            reach: Reach::default(),
        })
    }

    /// The same, for a seat whose agent is Ollama or is not.
    pub fn ollama(self, ollama: bool) -> Api {
        Api { ollama, ..self }
    }

    /// The same, thinking this much before it answers: "none", "low", "medium" or "high", and
    /// "xhigh" and "max" in the makers' own formats. Claude has no "none". Anything else is not sent.
    pub fn thinking(self, thinking: &str) -> Api {
        let thinking = thinking.trim().to_lowercase();
        let levels: &[&str] = match self.provider.api {
            Format::Chat => &["none", "low", "medium", "high"],
            Format::Messages => &["low", "medium", "high", "xhigh", "max"],
            Format::Responses => &["none", "low", "medium", "high", "xhigh", "max"],
        };
        let known = levels.contains(&thinking.as_str());
        Api { thinking: if known { thinking } else { String::new() }, ..self }
    }

    /// The same, able to look at this; a server that takes no tools is not.
    pub fn reach(self, reach: Reach) -> Api {
        let reach = if self.provider.tools == Tools::None { Reach::default() } else { reach };
        Api { reach, ..self }
    }

    /// Names of the MCP servers this model may use.
    pub fn connectors(&self) -> Vec<String> {
        self.connectors.iter().map(|c| c.name.clone()).collect()
    }

    fn limit(&self) -> Duration {
        if self.connectors.is_empty() && self.reach.is_empty() { self.timeout } else { self.timeout.max(TOOL_TIMEOUT) }
    }

    /// What a request opens with, as `opening` has it, in the server's own format.
    fn open(&self, system: &str, prompt: &Prompt, pictures: bool) -> Vec<Value> {
        let messages = opening(system, prompt, pictures, self.provider.alternate);
        match self.provider.api {
            Format::Chat => messages,
            Format::Messages => messages::history(messages),
            Format::Responses => responses::history(messages),
        }
    }

    /// One request to the model: what it is sent, and what it answered.
    fn ask(&self, agent: &ureq::Agent, history: &[Value], tools: &[Value]) -> Result<Turn> {
        let (model, thinking) = (&self.model, &self.thinking);
        match self.provider.api {
            Format::Chat => {
                let (status, text) = self.post(agent, "chat/completions", &body(model, thinking, history, tools))?;
                Ok(Turn { usage: usage(&text), ..Turn::chat(message(status, &text)?) })
            }
            Format::Messages => {
                let facts = self.facts(agent);
                let body = messages::body(model, thinking, &facts, history, tools);
                let (status, text) = self.post(agent, "messages", &body)?;
                messages::read(&answered(status, &text)?)
            }
            Format::Responses => {
                let key = (self.provider.url.clone(), model.clone());
                let refused = || UNSUMMED.lock().unwrap_or_else(PoisonError::into_inner);
                let summary = !refused().contains(&key);
                let ask =
                    |summary| self.post(agent, "responses", &responses::body(model, thinking, summary, history, tools));
                let (mut status, mut text) = ask(summary)?;
                // OpenAI gives summaries only to models that reason and accounts it has verified.
                if summary && status == 400 && text.contains("summary") {
                    (status, text) = ask(false)?;
                    if (200..300).contains(&status) {
                        refused().push(key);
                    }
                }
                responses::read(&answered(status, &text)?)
            }
        }
    }

    /// Send a request to one of the server's addresses: the status and text of its answer.
    fn post(&self, agent: &ureq::Agent, path: &str, body: &Value) -> Result<(u16, String)> {
        let url = format!("{}/{path}", self.provider.url.trim_end_matches('/'));
        let mut response = keyed(agent.post(&url), &self.provider).send_json(body).map_err(plain)?;
        let status = response.status().as_u16();
        Ok((status, response.body_mut().read_to_string().map_err(plain)?))
    }

    /// What Anthropic says of the model, asked once a run: which fields it takes. A server that
    /// answers without saying is not asked again; one that is not reached, or is busy, is.
    fn facts(&self, agent: &ureq::Agent) -> messages::Facts {
        let key = (self.provider.url.clone(), self.model.clone());
        let known = || FACTS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(facts) = known().get(&key) {
            return facts.clone();
        }
        let url = format!("{}/models/{}", self.provider.url.trim_end_matches('/'), self.model);
        let Ok(mut response) = keyed(agent.get(&url), &self.provider).call() else { return Default::default() };
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let model: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if let Some(size) = model["max_input_tokens"].as_u64().filter(|size| *size > 0) {
            note_size(&self.provider, &self.model, size);
        }
        let facts = messages::facts(&model);
        if status == 404 || (200..300).contains(&status) {
            known().insert(key, facts.clone());
        }
        facts
    }

    /// Asks the model, and runs the tools it asks for until it answers in words. `stop` is
    /// set once nobody waits for the reply: no tool is called after that.
    fn converse(&self, system: &str, prompt: &Prompt, stop: &AtomicBool, used: &Uses) -> Result<Answer> {
        let agent = agent(self.limit());
        // Each tool is offered as `server__tool`, and found again by that name. The project
        // tools have no session: they run here.
        let (mut sessions, mut tools, mut offered) = (Vec::new(), Vec::new(), Vec::new());
        for server in &self.connectors {
            let mut session = Session::open(server, self.limit())?;
            for tool in session.tools()? {
                let name = format!("{}__{}", server.name, tool.name);
                tools.push(function(&name, &tool.description, tool.schema));
                offered.push((name, Some(sessions.len()), tool.name));
            }
            sessions.push(session);
        }
        for (tool, description, schema) in project::tools(&self.reach) {
            let name = format!("{}__{tool}", project::SERVER);
            tools.push(function(&name, description, schema));
            offered.push((name, None, tool));
        }
        // A server that cannot take tools is told of them in words, and sent none.
        let text = self.provider.tools == Tools::Text && !tools.is_empty();
        let system = if text { format!("{system}\n\n{}", manual(&tools)) } else { system.to_string() };
        let sent = if text { Vec::new() } else { tools };
        let mut history = self.open(&system, prompt, true);
        // What it thought before each round of tools, and before its answer.
        let mut thoughts = Vec::new();
        // Each round is a request of its own, and counts.
        let mut spent = None;
        for round in 0..=ROUNDS {
            let turn = match self.ask(&agent, &history, &sent) {
                // A server that takes no pictures refuses the request: it is asked again with them
                // named in words.
                Err(_) if round == 0 && prompt.files.iter().any(|f| matches!(f.kind, Kind::Image(_))) => {
                    history = self.open(&system, prompt, false);
                    self.ask(&agent, &history, &sent)?
                }
                asked => asked?,
            };
            let took = turn.usage;
            spent = Usage::plus(spent, took);
            let names: Vec<&str> = offered.iter().map(|(name, ..)| name.as_str()).collect();
            thoughts.extend(Some(turn.thought.clone()).filter(|t| !t.is_empty()));
            let mut calls = if text { written(&turn.text, &names) } else { turn.calls.clone() };
            // A call left in the text is run all the same, and answered in words like a written one.
            // A server told of its tools in words may still answer in its own markup.
            let loose = text || calls.is_empty();
            if calls.is_empty() && self.provider.api == Format::Chat {
                calls = leaked(&turn.text);
            }
            if calls.is_empty() {
                return Ok(Answer {
                    text: turn.said()?,
                    thought: thoughts.join("\n\n"),
                    usage: spent,
                    held: took.map(|took| Held { tokens: took.input, window: size(&self.provider, &self.model) }),
                    ..Answer::default()
                });
            }
            // The whole message goes back, with whatever the server wants to see again.
            history.extend(turn.back);
            let (mut results, mut given) = (String::new(), Vec::new());
            for (id, name, arguments) in calls {
                anyhow::ensure!(!stop.load(Ordering::Relaxed), "cancelled");
                let answer = match (offered.iter().find(|(offered, ..)| *offered == name), arguments) {
                    (Some((_, Some(session), tool)), Ok(arguments)) => sessions[*session].call(tool, arguments),
                    (Some((_, None, tool)), Ok(arguments)) => project::call(&self.reach, tool, &arguments),
                    (Some(_), Err(wrong)) => Err(anyhow::anyhow!("{wrong}")),
                    (None, _) => Err(anyhow::anyhow!("there is no tool {name}")),
                };
                let (server, tool) = name.split_once("__").unwrap_or(("", &name));
                let failed = answer.as_ref().err().map(|e| format!("{e:#}"));
                let wrong = failed.is_some();
                record(used, Used { server: server.to_string(), tool: tool.to_string(), failed });
                let answer = answer.unwrap_or_else(|e| format!("Error: {e:#}"));
                if loose {
                    results.push_str(&format!("Result of {name}:\n{answer}\n\n"));
                } else {
                    given.push((id, answer, wrong));
                }
            }
            if loose {
                results.push_str("Answer in words now, or use another tool.");
                history.push(json!({ "role": "user", "content": results }));
            } else {
                history.extend(match self.provider.api {
                    Format::Chat => given.into_iter().map(result).collect(),
                    Format::Messages => messages::results(given),
                    Format::Responses => responses::results(given),
                });
            }
        }
        bail!("kept using tools without answering")
    }
}

/// What Anthropic said of its models this run, by the server's address and the model.
static FACTS: Mutex<BTreeMap<(String, String), messages::Facts>> = Mutex::new(BTreeMap::new());
/// The models, by their server's address, refused a summary of their reasoning this run.
static UNSUMMED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// One answer of a model, whatever format it came in.
#[derive(Debug, Default)]
struct Turn {
    /// What it wrote, with any `<think>` block still in it.
    text: String,
    thought: String,
    calls: Vec<Call>,
    usage: Option<Usage>,
    /// It ran out of tokens before it was done.
    cut: bool,
    /// What goes back to the server before the results of its tools.
    back: Vec<Value>,
}

impl Turn {
    /// The answer in a chat completion's message.
    fn chat(message: Value) -> Turn {
        Turn {
            text: message["content"].as_str().unwrap_or("").to_string(),
            thought: thought(&message),
            calls: calls(&message),
            back: vec![message],
            ..Turn::default()
        }
    }

    /// What it says, less any `<think>` block at its start. A model that stops after its reasoning
    /// has some servers send that as the answer too: it said nothing then.
    fn said(&self) -> Result<String> {
        let copied = !self.thought.is_empty() && self.text.trim() == self.thought;
        let text = if copied { "" } else { split_think(&self.text).1.trim() };
        anyhow::ensure!(!text.is_empty() || !self.cut, "the model ran out of room before it answered");
        anyhow::ensure!(!copied, "the model thought, but gave no answer");
        anyhow::ensure!(!text.is_empty(), "the model said nothing");
        Ok(text.to_string())
    }
}

/// What one tool gave, as a chat completion's message.
fn result((id, result, _): (String, String, bool)) -> Value {
    json!({ "role": "tool", "tool_call_id": id, "content": result })
}

/// What the model is told, which the makers' formats take apart, and the conversation after it.
fn apart(history: &[Value]) -> (&str, &[Value]) {
    match history.split_first() {
        Some((first, rest)) if first["role"] == "system" => (first["content"].as_str().unwrap_or(""), rest),
        _ => ("", history),
    }
}

impl Backend for Api {
    fn reply(&self, system: &str, prompt: &Prompt, cancel: &AtomicBool, used: &Uses) -> Result<Answer> {
        // The request blocks, so it runs beside this thread, which watches the clock and `cancel`.
        let (done, result) = mpsc::channel();
        let (api, system, prompt, used) = (self.clone(), system.to_string(), prompt.clone(), used.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || drop(done.send(api.converse(&system, &prompt, &stopped, &used))));
        if self.ollama {
            asked(&self.provider, &self.model);
        }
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
        if result.is_ok() {
            self.learn();
        }
        result
    }
}

impl Api {
    /// Find out what the model takes, beside the reply that is in: it is loaded now, so Ollama can
    /// say what it gave it. Any other server is asked for its list of models once a run: one that
    /// did not answer is asked again after the next reply.
    fn learn(&self) {
        let (provider, model, ollama) = (self.provider.clone(), self.model.clone(), self.ollama);
        let once = !asks_ollama(&provider, ollama);
        // Anthropic said it before the reply (`facts`).
        if once && (size(&provider, &model).is_some() || listed_before(&provider)) {
            return;
        }
        std::thread::spawn(move || {
            if capacity(&provider, &model, ollama, Duration::from_secs(10)).is_err() && once {
                unlisted(&provider);
            }
        });
    }
}

/// What each model takes, by its server's address and its name, as far as the servers said this run.
static SIZES: Mutex<BTreeMap<(String, String), u64>> = Mutex::new(BTreeMap::new());
/// The servers asked for their list of models by `learn`, whether or not it held any sizes.
static LISTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The most a model takes in one request, if its server has said so this run. Asks nobody.
pub fn size(provider: &Provider, model: &str) -> Option<u64> {
    let key = (provider.url.clone(), model.trim().to_string());
    SIZES.lock().unwrap_or_else(PoisonError::into_inner).get(&key).copied()
}

fn note_size(provider: &Provider, model: &str, size: u64) {
    let key = (provider.url.clone(), model.trim().to_string());
    SIZES.lock().unwrap_or_else(PoisonError::into_inner).insert(key, size);
}

/// Whether a server's list was asked for before; it counts as asked from here on, so it is not
/// asked twice at once.
fn listed_before(provider: &Provider) -> bool {
    let mut listed = LISTED.lock().unwrap_or_else(PoisonError::into_inner);
    let before = listed.contains(&provider.url);
    if !before {
        listed.push(provider.url.clone());
    }
    before
}

/// A server's list could not be read: it is asked again.
fn unlisted(provider: &Provider) {
    LISTED.lock().unwrap_or_else(PoisonError::into_inner).retain(|url| *url != provider.url);
}

/// Whether Ollama's own addresses may be asked: for an Ollama seat's keyless server at `/v1` alone.
fn asks_ollama(provider: &Provider, ollama: bool) -> bool {
    ollama && provider.key.is_empty() && ollama_root(&provider.url).is_some()
}

/// The most a model takes in one request, asked of its server: an Ollama seat's for the context it
/// loaded the model with, or else its description, and any other for its list of models. `None`
/// when it does not say. No model is loaded for it.
pub fn capacity(provider: &Provider, model: &str, ollama: bool, limit: Duration) -> Result<Option<u64>> {
    if !asks_ollama(provider, ollama) {
        models(provider, limit)?;
        return Ok(size(provider, model));
    }
    let root = ollama_root(&provider.url).unwrap_or_default();
    let mut response = headed(agent(limit).get(format!("{root}/api/ps")), provider).call().map_err(plain)?;
    let text = response.body_mut().read_to_string().map_err(plain)?;
    if let Some(held) = loaded_size(&text, model) {
        note_size(provider, model, held);
        return Ok(Some(held));
    }
    Ok(abilities(provider, model, limit)?.and_then(|able| able.context.or(able.most)))
}

/// The context a model is loaded with, in an `api/ps` answer.
fn loaded_size(text: &str, model: &str) -> Option<u64> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let ours = |held: &&Value| held["name"].as_str().is_some_and(|name| same_model(name, model.trim()));
    answer["models"].as_array()?.iter().find(ours)?["context_length"].as_u64()
}

/// Whether Ollama's name for a model is the one asked for. A name without a tag is `:latest`.
fn same_model(held: &str, asked: &str) -> bool {
    held == asked || held.strip_suffix(":latest") == Some(asked)
}

/// The sizes in a `models` answer: `context_length` (OpenRouter, xAI), `max_model_len` (vLLM) or
/// `max_input_tokens` (Anthropic). It is no part of OpenAI's own format, so most servers say none.
fn sizes(text: &str) -> Vec<(String, u64)> {
    let answer: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let data = answer["data"].as_array().map(Vec::as_slice).unwrap_or_default();
    let of = |model: &Value| {
        let named = [&model["context_length"], &model["max_model_len"], &model["max_input_tokens"]];
        let size = named.into_iter().find_map(Value::as_u64)?;
        let id = model["id"].as_str()?;
        Some((id.strip_prefix("models/").unwrap_or(id).to_string(), size)).filter(|(_, size)| *size > 0)
    };
    data.iter().filter_map(of).collect()
}

/// Models asked of Ollama this run by its own seats: it keeps a model loaded for minutes after its
/// last request. A server of one's own is never noted, whatever its address: it may be a gateway
/// others share. Nor is one with a key, or one not at Ollama's `/v1`.
static ASKED: Mutex<Vec<(Provider, String)>> = Mutex::new(Vec::new());

fn asked(provider: &Provider, model: &str) {
    if !provider.key.is_empty() || ollama_root(&provider.url).is_none() {
        return;
    }
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if !asked.iter().any(|(p, m)| p.url == provider.url && m == model) {
        asked.push((provider.clone(), model.to_string()));
    }
}

/// Ollama's own address from its OpenAI-style one: `http://host:11434/v1` is `http://host:11434`.
fn ollama_root(url: &str) -> Option<&str> {
    url.trim_end_matches('/').strip_suffix("/v1")
}

/// Unload the models asked this run that an Ollama server still holds, to free its memory now
/// rather than minutes later. Others' models on it stay. Only the servers of Ollama seats are
/// asked (`asked`); no other server is sent anything.
pub fn unload() {
    let asked = std::mem::take(&mut *ASKED.lock().unwrap_or_else(PoisonError::into_inner));
    let agent = agent(Duration::from_secs(2));
    let mut done: Vec<&str> = Vec::new();
    for (provider, _) in &asked {
        let Some(root) = ollama_root(&provider.url) else { continue };
        if done.contains(&root) {
            continue;
        }
        done.push(root);
        let Ok(mut response) = headed(agent.get(format!("{root}/api/ps")), provider).call() else { continue };
        let Ok(text) = response.body_mut().read_to_string() else { continue };
        let ours: Vec<&str> = asked.iter().filter(|(p, _)| p.url == provider.url).map(|(_, m)| m.as_str()).collect();
        for name in loaded(&text, &ours) {
            let request = headed(agent.post(format!("{root}/api/generate")), provider);
            let _ = request.send_json(json!({ "model": name, "keep_alive": 0 }));
        }
    }
}

/// A request with the provider's own headers, such as a gateway's key.
fn headed<B>(request: ureq::RequestBuilder<B>, provider: &Provider) -> ureq::RequestBuilder<B> {
    provider.headers.iter().fold(request, |request, (name, value)| request.header(name, value))
}

/// A request with the key, the provider's own headers, and what its format wants said.
pub(crate) fn keyed<B>(request: ureq::RequestBuilder<B>, provider: &Provider) -> ureq::RequestBuilder<B> {
    let mut request = headed(request, provider);
    if !provider.key.is_empty() {
        request = request.header("Authorization", format!("Bearer {}", provider.key));
    }
    let said = provider.headers.keys().any(|name| name.eq_ignore_ascii_case("anthropic-version"));
    if provider.api == Format::Messages && !said {
        request = request.header("anthropic-version", messages::VERSION);
    }
    request
}

/// The models in an `api/ps` answer that are among `ours`.
fn loaded(text: &str, ours: &[&str]) -> Vec<String> {
    let answer: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let models = answer["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    models
        .iter()
        .filter_map(|model| model["name"].as_str())
        .filter(|held| ours.iter().any(|asked| same_model(held, asked.trim())))
        .map(String::from)
        .collect()
}

/// The models a server offers, from its OpenAI-style `models` list, sorted. What it says of their
/// sizes is kept (`size`).
pub fn models(provider: &Provider, limit: Duration) -> Result<Vec<String>> {
    anyhow::ensure!(provider.url.starts_with("http"), "its url in providers.toml is not a web address");
    // Anthropic sends its list in pages, of 20 unless asked for more.
    let page = if provider.api == Format::Messages { "?limit=1000" } else { "" };
    let url = format!("{}/models{page}", provider.url.trim_end_matches('/'));
    let mut response = keyed(agent(limit).get(&url), provider).call().map_err(plain)?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(plain)?;
    let names = listed(status, &text)?;
    sizes(&text).into_iter().for_each(|(model, size)| note_size(provider, &model, size));
    Ok(names)
}

/// The model names in a `models` answer. Gemini puts `models/` before each; chat takes them without.
fn listed(status: u16, text: &str) -> Result<Vec<String>> {
    let answer: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    if let Some(why) = reason(&answer) {
        bail!("the server said {status}: {why}");
    }
    if !(200..300).contains(&status) {
        bail!("the server said {status}");
    }
    let data = answer["data"].as_array().ok_or_else(|| anyhow::anyhow!("the server sent no list of models"))?;
    let mut names: Vec<String> = data
        .iter()
        .filter_map(|model| model["id"].as_str())
        .map(|id| id.strip_prefix("models/").unwrap_or(id).to_string())
        .filter(|id| !id.is_empty())
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

/// What an Ollama server says one of its models can do, for the settings to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Abilities {
    /// It reasons before it answers, so `reasoning_effort` means something to it.
    pub thinks: bool,
    /// It reads pictures.
    pub sees: bool,
    /// It takes tools.
    pub tools: bool,
    /// The context its Modelfile sets (`num_ctx`), when it sets one.
    pub context: Option<u64>,
    /// The most it was made for, whatever Ollama loads it with.
    pub most: Option<u64>,
}

/// What a model on an Ollama server can do, from `api/show`: that reads the model's description
/// and loads nothing. `None` for a server that is not Ollama's (a key, or no `/v1` address), which
/// is not asked at all, and for an Ollama too old to say.
pub fn abilities(provider: &Provider, model: &str, limit: Duration) -> Result<Option<Abilities>> {
    let model = model.trim();
    let Some(root) = ollama_root(&provider.url).filter(|_| provider.key.is_empty() && !model.is_empty()) else {
        return Ok(None);
    };
    anyhow::ensure!(root.starts_with("http"), "its url in providers.toml is not a web address");
    let request = headed(agent(limit).post(format!("{root}/api/show")), provider);
    let mut response = request.send_json(json!({ "model": model })).map_err(plain)?;
    let text = response.body_mut().read_to_string().map_err(plain)?;
    Ok(shown(&text))
}

/// The abilities in an `api/show` answer; none when it lists no capabilities.
fn shown(text: &str) -> Option<Abilities> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let can: Vec<&str> = answer["capabilities"].as_array()?.iter().filter_map(Value::as_str).collect();
    let context = answer["parameters"].as_str().and_then(|parameters| {
        parameters.lines().find_map(|line| line.trim().strip_prefix("num_ctx")?.trim().parse().ok())
    });
    let most = answer["model_info"]
        .as_object()
        .and_then(|info| info.iter().find(|(key, _)| key.ends_with(".context_length"))?.1.as_u64());
    Some(Abilities {
        thinks: can.contains(&"thinking"),
        sees: can.contains(&"vision"),
        tools: can.contains(&"tools"),
        context,
        most,
    })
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

fn body(model: &str, thinking: &str, messages: &[Value], tools: &[Value]) -> Value {
    let mut body = json!({ "model": model, "messages": messages });
    if !thinking.is_empty() {
        body["reasoning_effort"] = thinking.into();
    }
    if !tools.is_empty() {
        body["tools"] = tools.into();
    }
    body
}

/// A tool as the model is offered it.
/// The user message of a request: the transcript with the files written out, and with
/// `pictures` each image as a part of its own, named. PDFs always go as their text. The images
/// come first and the transcript last: a small model answers whatever it reads last.
fn user_content(prompt: &Prompt, pictures: bool) -> Value {
    let takes = |kind| pictures && matches!(kind, Kind::Image(_));
    user(&prompt.whole(takes), prompt.written(takes))
}

/// A user message: the images, each named, then the text.
fn user(images: &[&Attachment], text: String) -> Value {
    if images.is_empty() {
        return json!({ "role": "user", "content": text });
    }
    let mut parts = Vec::new();
    for image in images {
        let Kind::Image(mime) = image.kind else { continue };
        let url = format!("data:{mime};base64,{}", base64(&image.bytes));
        parts.push(json!({ "type": "text", "text": format!("Attached image {}:", image.name) }));
        parts.push(json!({ "type": "image_url", "image_url": { "url": url } }));
    }
    parts.push(json!({ "type": "text", "text": text }));
    json!({ "role": "user", "content": parts })
}

/// What a request opens with: what the model is told, then the conversation. That is one user
/// message, or with `turns` (the server's `alternate`) a message per turn: what the seat said
/// itself as the assistant, the rest as the user, from a user message to a user message. The
/// files written out open the first of them; the images and what follows the transcript are
/// in the last, so the message to answer is still read last.
fn opening(system: &str, prompt: &Prompt, pictures: bool, turns: bool) -> Vec<Value> {
    let mut messages = vec![json!({ "role": "system", "content": system })];
    if !turns || prompt.parts.is_empty() {
        messages.push(user_content(prompt, pictures));
        return messages;
    }
    let takes = |kind| pictures && matches!(kind, Kind::Image(_));
    let mut parts = prompt.parts.clone();
    if parts[0].mine {
        parts.insert(0, Part { mine: false, text: "(The call so far.)".into() });
    }
    parts[0].text = format!("{}{}", attach::written(&prompt.files, takes), parts[0].text);
    match parts.last_mut() {
        Some(last) if !last.mine => last.text = format!("{}\n\n{}", last.text, prompt.tail),
        _ => parts.push(Part { mine: false, text: prompt.tail.clone() }),
    }
    let last = parts.len() - 1;
    for (at, part) in parts.into_iter().enumerate() {
        messages.push(match (part.mine, at == last) {
            (true, _) => json!({ "role": "assistant", "content": part.text }),
            (false, true) => user(&prompt.whole(takes), part.text),
            (false, false) => json!({ "role": "user", "content": part.text }),
        });
    }
    messages
}

fn function(name: &str, description: &str, schema: Value) -> Value {
    json!({ "type": "function", "function": { "name": name, "description": description, "parameters": schema } })
}

/// One use of a tool a model asks for: the call's id, the tool's name, and its arguments or
/// what was wrong with them.
type Call = (String, String, Result<Value, String>);

/// What a model that is sent no tools is told about them, after everything else it is told.
fn manual(tools: &[Value]) -> String {
    let mut out = String::from(
        "Your tools are listed below. To use one, write its name as a tag around its arguments as \
         JSON, like <NAME>{\"key\": \"value\"}</NAME>, or <NAME>{}</NAME> for no arguments, and \
         nothing else in that message. You are then given the result, and answer in words. Never \
         write a result yourself, and never say a tool was used unless you were given its result. \
         Nobody else sees these tags or the results.\n",
    );
    for tool in tools {
        let function = &tool["function"];
        let name = function["name"].as_str().unwrap_or("");
        let description = function["description"].as_str().unwrap_or("").trim();
        out.push_str(&format!("\n<{name}>: {description}\nArguments (JSON Schema): {}\n", function["parameters"]));
    }
    out
}

/// The uses of a tool written out in a message, as `manual` asks for them. A tag counts when it
/// names one of the `offered` tools, in full or by the part after `__` where only one has it, or
/// when it holds a JSON object: that one is answered with "no such tool".
fn written(text: &str, offered: &[&str]) -> Vec<Call> {
    let named = |tag: &str| {
        let short: Vec<&&str> =
            offered.iter().filter(|name| name.split_once("__").is_some_and(|(_, tool)| tool == tag)).collect();
        offered.iter().find(|name| **name == tag).or(if short.len() == 1 { Some(short[0]) } else { None }).copied()
    };
    let (mut calls, mut rest) = (Vec::new(), text);
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('>') else { break };
        // A model now and then leaves a quote or a space at the end of the name.
        let tag = rest[..end].trim_end_matches(['"', '\'', ' ']);
        let plain = !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let Some(close) = plain.then(|| rest.find(&format!("</{tag}>"))).flatten() else { continue };
        let inside = rest[end + 1..close].trim();
        let arguments = if inside.is_empty() { Some(json!({})) } else { serde_json::from_str(inside).ok() };
        let arguments = arguments.filter(Value::is_object);
        let call = match (named(tag), arguments) {
            (Some(name), Some(arguments)) => Some((name.to_string(), Ok(arguments))),
            (Some(name), None) => Some((name.to_string(), Err("the arguments were not a JSON object".to_string()))),
            (None, Some(arguments)) if !inside.is_empty() => Some((tag.to_string(), Ok(arguments))),
            (None, _) => None,
        };
        if let Some((name, arguments)) = call {
            calls.push((String::new(), name, arguments));
            rest = &rest[close + tag.len() + 3..];
        }
    }
    calls
}

/// The uses of a tool in DeepSeek's own markup (`<｜DSML｜invoke name="…">` around
/// `<｜DSML｜parameter name="…">` tags), which its server now and then leaves in the text
/// instead of in `tool_calls`. Other tags are text; a call that is cut short is dropped.
fn leaked(text: &str) -> Vec<Call> {
    fn bare(tag: &str) -> &str {
        tag.trim_start_matches(|c: char| c.is_whitespace() || "|｜".contains(c))
    }
    // Each tag of the markup: whether it closes, what it says, where it starts and ends.
    let (mut tags, mut at) = (Vec::new(), 0);
    while let Some(start) = text[at..].find('<').map(|i| at + i) {
        at = start + 1;
        let Some(end) = text[at..].find('>').map(|i| at + i) else { break };
        let inner = bare(&text[at..end]);
        let (closes, inner) = inner.strip_prefix('/').map_or((false, inner), |rest| (true, bare(rest)));
        let Some(inner) = inner.strip_prefix("DSML") else { continue };
        tags.push((closes, bare(inner), start, end + 1));
        at = end + 1;
    }
    let attribute = |tag: &str, key: &str| {
        let from = tag.find(&format!("{key}=\""))? + key.len() + 2;
        tag[from..].split('"').next().map(str::to_string)
    };
    let (mut calls, mut open) = (Vec::new(), None::<(String, serde_json::Map<String, Value>)>);
    for (n, &(closes, tag, _, end)) in tags.iter().enumerate() {
        if tag.starts_with("invoke") && closes {
            calls.extend(open.take().map(|(name, arguments)| (String::new(), name, Ok(Value::Object(arguments)))));
        } else if tag.starts_with("invoke") {
            open = attribute(tag, "name").map(|name| (name, serde_json::Map::new()));
        } else if tag.starts_with("parameter") && !closes {
            let (Some((_, arguments)), Some(key), Some(&(true, _, close, _))) =
                (open.as_mut(), attribute(tag, "name"), tags.get(n + 1))
            else {
                continue;
            };
            // A value is text unless the tag says otherwise: then it is JSON.
            let value = &text[end..close];
            let json = attribute(tag, "string").as_deref() == Some("false");
            let value = json.then(|| serde_json::from_str(value.trim()).ok()).flatten().unwrap_or_else(|| value.into());
            arguments.insert(key, value);
        }
    }
    calls
}

/// The tools a message asks for.
fn calls(message: &Value) -> Vec<Call> {
    let calls = message["tool_calls"].as_array().map(Vec::as_slice).unwrap_or_default();
    let call = |call: &Value| {
        let function = &call["function"];
        // The arguments come as JSON in a string; a model that sends none means none.
        let arguments = function["arguments"].as_str().and_then(|text| serde_json::from_str(text).ok());
        let arguments = arguments.filter(Value::is_object).unwrap_or_else(|| json!({}));
        (
            call["id"].as_str().unwrap_or("").to_string(),
            function["name"].as_str().unwrap_or("").to_string(),
            Ok(arguments),
        )
    };
    calls.iter().map(call).collect()
}

/// Why a server refused, from its answer: OpenAI's `error`, Gemini's wrapped in a list, or
/// FastAPI's `detail` (Open WebUI). Cut short, since it is shown.
fn reason(answer: &Value) -> Option<String> {
    let error = [&answer["error"], &answer[0]["error"]].into_iter().find(|e| !e.is_null());
    let why = match error {
        Some(error) => error["message"].as_str().or(error.as_str()).unwrap_or("no reason given"),
        None => answer["detail"].as_str()?,
    };
    Some(why.chars().take(300).collect())
}

/// A server's answer, or what it said was wrong.
pub(crate) fn answered(status: u16, text: &str) -> Result<Value> {
    let answer: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    if let Some(why) = reason(&answer) {
        bail!("the server said {status}: {why}");
    }
    if !(200..300).contains(&status) {
        bail!("the server said {status}");
    }
    Ok(answer)
}

/// The model's message in a chat completion, or what the server said was wrong.
fn message(status: u16, text: &str) -> Result<Value> {
    let answer = answered(status, text)?;
    let message = answer["choices"][0]["message"].clone();
    anyhow::ensure!(message.is_object(), "the server's answer had no message in it");
    Ok(message)
}

/// The tokens a server's answer says it took. Some leave the reasoning out of `completion_tokens`
/// but not out of the total.
fn usage(text: &str) -> Option<Usage> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let usage = &answer["usage"];
    let input = usage["prompt_tokens"].as_u64()?;
    // DeepSeek has a name of its own for what was cached.
    let cached = [&usage["prompt_tokens_details"]["cached_tokens"], &usage["prompt_cache_hit_tokens"]];
    let total = usage["total_tokens"].as_u64().unwrap_or(0);
    Some(Usage {
        input,
        cached: cached.into_iter().find_map(Value::as_u64).unwrap_or(0),
        output: usage["completion_tokens"].as_u64().unwrap_or(0).max(total.saturating_sub(input)),
    })
}

/// The reasoning a message shows: DeepSeek's `reasoning_content`, the `reasoning` of Ollama and
/// OpenRouter, or a `<think>` block its text starts with.
fn thought(message: &Value) -> String {
    let field = [&message["reasoning_content"], &message["reasoning"]].into_iter().find_map(|r| r.as_str());
    let tagged = split_think(message["content"].as_str().unwrap_or("")).0;
    [field.unwrap_or(""), tagged].iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Text split into the `<think>` block it starts with and the rest. Some models leave out the
/// opening tag, and an unclosed block is all thinking.
fn split_think(text: &str) -> (&str, &str) {
    let trimmed = text.trim_start();
    if let Some(inside) = trimmed.strip_prefix("<think>") {
        return inside.split_once("</think>").unwrap_or((inside, ""));
    }
    text.split_once("</think>").unwrap_or(("", text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_go_as_parts_and_otherwise_in_words() {
        use crate::attach::Attachment;
        let file = |name: &str, kind, bytes: &[u8]| Attachment { name: name.into(), kind, bytes: bytes.to_vec() };
        let prompt = Prompt {
            text: "Me: look [attached: a.png, b.txt]".into(),
            files: vec![file("a.png", Kind::Image("image/png"), b"png"), file("b.txt", Kind::Text, b"hello")],
            ..Prompt::default()
        };
        let sent = user_content(&prompt, true);
        let parts = sent["content"].as_array().unwrap();
        assert_eq!(parts[0]["text"], "Attached image a.png:");
        assert_eq!(parts[1]["image_url"]["url"], "data:image/png;base64,cG5n");
        let text = parts[2]["text"].as_str().unwrap();
        assert!(text.contains("<file name=\"b.txt\">\nhello"));
        assert!(text.ends_with("Me: look [attached: a.png, b.txt]\n"));
        let words = user_content(&prompt, false);
        assert!(words["content"].as_str().unwrap().contains("(Image a.png: you cannot see images here.)"));
        assert!(user_content(&Prompt::text("hi"), true)["content"].is_string());
    }

    #[test]
    fn a_server_that_takes_turns_is_sent_the_seats_own_lines_as_the_assistant() {
        use crate::attach::Attachment;
        let file = |name: &str, kind, bytes: &[u8]| Attachment { name: name.into(), kind, bytes: bytes.to_vec() };
        let part = |mine, text: &str| Part { mine, text: text.into() };
        let prompt = Prompt {
            text: "flat".into(),
            files: vec![file("a.png", Kind::Image("image/png"), b"png"), file("b.txt", Kind::Text, b"hello")],
            parts: vec![
                part(false, "Me: look [attached: a.png, b.txt]"),
                part(true, "A cat. @me"),
                part(false, "Me: sure?"),
            ],
            tail: "You are GPT.".into(),
        };
        let sent = opening("rules", &prompt, true, true);
        let roles: Vec<&str> = sent.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        let first = sent[1]["content"].as_str().unwrap();
        assert!(first.starts_with("Files attached to the conversation:\n<file name=\"b.txt\">"));
        assert!(first.ends_with("Me: look [attached: a.png, b.txt]"));
        assert_eq!(sent[2]["content"], "A cat. @me");
        let last = sent[3]["content"].as_array().unwrap();
        assert_eq!(last[1]["image_url"]["url"], "data:image/png;base64,cG5n");
        assert_eq!(last[2]["text"], "Me: sure?\n\nYou are GPT.");
        // Without pictures the image is named in words, in the first message.
        let words = opening("rules", &prompt, false, true);
        assert!(words[1]["content"].as_str().unwrap().contains("(Image a.png: you cannot see images here.)"));
        assert_eq!(words[3]["content"], "Me: sure?\n\nYou are GPT.");
        // A transcript that opens or ends on the seat's own line still goes from user to user.
        let own = Prompt { parts: vec![part(true, "Hi. @me")], tail: "You are GPT.".into(), ..Prompt::default() };
        let sent = opening("rules", &own, true, true);
        let said: Vec<(&str, &str)> =
            sent.iter().map(|m| (m["role"].as_str().unwrap(), m["content"].as_str().unwrap())).collect();
        assert_eq!(
            said,
            [("system", "rules"), ("user", "(The call so far.)"), ("assistant", "Hi. @me"), ("user", "You are GPT.")]
        );
        // A server that takes one message gets the transcript as before.
        assert_eq!(opening("rules", &prompt, true, false).len(), 2);
        assert_eq!(opening("rules", &Prompt::text("hi"), true, true).len(), 2);
    }

    #[test]
    fn a_servers_models_are_listed() {
        let ollama = r#"{"object":"list","data":[{"id":"qwen3:8b"},{"id":"llama3.2:latest"}]}"#;
        assert_eq!(listed(200, ollama).unwrap(), ["llama3.2:latest", "qwen3:8b"]);
        let gemini = r#"{"data":[{"id":"models/gemini-2.5-flash"}]}"#;
        assert_eq!(listed(200, gemini).unwrap(), ["gemini-2.5-flash"]);
        let refused = r#"{"error":{"message":"bad key"}}"#;
        assert_eq!(listed(401, refused).unwrap_err().to_string(), "the server said 401: bad key");
        let fastapi = r#"{"detail":"Not authenticated"}"#;
        assert_eq!(listed(401, fastapi).unwrap_err().to_string(), "the server said 401: Not authenticated");
        assert!(listed(200, "{}").is_err());
    }

    fn said(message: &Value) -> Result<String> {
        Turn::chat(message.clone()).said()
    }

    #[test]
    fn the_reply_is_the_first_choices_message() {
        let answer = r#"{"choices":[{"message":{"role":"assistant","content":" Hi Ada. @ada "}}]}"#;
        assert_eq!(said(&message(200, answer).unwrap()).unwrap(), "Hi Ada. @ada");
        assert!(said(&message(200, r#"{"choices":[{"message":{"content":null}}]}"#).unwrap()).is_err());
        assert!(message(200, "{}").is_err());
    }

    #[test]
    fn reasoning_is_read_from_its_field_or_a_think_block_and_kept_out_of_the_reply() {
        let deepseek = json!({ "content": "Twelve.", "reasoning_content": "Count them." });
        assert_eq!((said(&deepseek).unwrap().as_str(), thought(&deepseek).as_str()), ("Twelve.", "Count them."));
        let ollama = json!({ "content": "Twelve.", "reasoning": " Count. " });
        assert_eq!(thought(&ollama), "Count.");
        let tagged = json!({ "content": "<think>\nCount them.\n</think>\n\nTwelve." });
        assert_eq!((said(&tagged).unwrap().as_str(), thought(&tagged).as_str()), ("Twelve.", "Count them."));
        let unopened = json!({ "content": "Count them.</think>Twelve." });
        assert_eq!((said(&unopened).unwrap().as_str(), thought(&unopened).as_str()), ("Twelve.", "Count them."));
        assert!(said(&json!({ "content": "<think>Still counting" })).is_err());
        let copied = json!({ "content": "Count them.\n", "reasoning_content": "\nCount them." });
        assert_eq!(said(&copied).unwrap_err().to_string(), "the model thought, but gave no answer");
        let plain = json!({ "content": "I think 2 < 3." });
        assert_eq!((said(&plain).unwrap().as_str(), thought(&plain).as_str()), ("I think 2 < 3.", ""));
    }

    #[test]
    fn a_message_may_ask_for_tools() {
        let asks = json!({ "role": "assistant", "content": null, "tool_calls": [
            { "id": "a", "type": "function", "function": { "name": "chess__make_move", "arguments": "{\"move\":\"e2e4\"}" } },
            { "id": "b", "type": "function", "function": { "name": "chess__get_board", "arguments": "" } },
        ] });
        let found = calls(&asks);
        assert_eq!(found[0], ("a".to_string(), "chess__make_move".to_string(), Ok(json!({ "move": "e2e4" }))));
        assert_eq!(found[1], ("b".to_string(), "chess__get_board".to_string(), Ok(json!({}))));
        assert!(calls(&json!({ "role": "assistant", "content": "Hi." })).is_empty());
        assert!(body("m", "", &[], &[]).get("tools").is_none());
        assert_eq!(body("m", "", &[], &[function("a__b", "", json!({}))])["tools"][0]["function"]["name"], "a__b");
    }

    #[test]
    fn calls_written_as_text_are_found() {
        let offered = ["chess__make_move", "chess__get_board", "casino__get_rules", "chess__get_rules"];
        let found = |text| {
            written(text, &offered).into_iter().map(|(_, name, arguments)| (name, arguments)).collect::<Vec<_>>()
        };
        // In full, by the tool's own name, and with nothing between the tags.
        assert_eq!(
            found("<chess__make_move>{\"move\": \"e2e4\"}</chess__make_move> Done! <get_board> </get_board>"),
            [
                ("chess__make_move".to_string(), Ok(json!({ "move": "e2e4" }))),
                ("chess__get_board".to_string(), Ok(json!({})))
            ]
        );
        // A name two servers share says too little; with arguments it is answered as unknown.
        assert!(found("<get_rules></get_rules>").is_empty());
        assert_eq!(found("<get_rules>{\"a\":1}</get_rules>")[0].0, "get_rules");
        assert_eq!(found("<delete_all>{\"sure\":true}</delete_all>")[0].0, "delete_all");
        let quoted = found("<chess__get_board\">{\"game_id\": \"x\"}</chess__get_board>");
        assert_eq!(quoted[0], ("chess__get_board".to_string(), Ok(json!({ "game_id": "x" }))));
        // Broken arguments are reported, not guessed at.
        assert!(found("<make_move>e2e4</make_move>")[0].1.is_err());
        // Anything else is just text.
        assert!(found("I think 2 < 3 and <b>bold</b>, <think>hm</think> or <make_move> unclosed").is_empty());
    }

    #[test]
    fn calls_left_in_the_text_are_found() {
        let text = "<｜DSML｜function_calls>\n<｜DSML｜invoke name=\"chess__make_move\">\n\
                    <｜DSML｜parameter name=\"token\" string=\"true\">z0y_9</｜DSML｜parameter>\n\
                    <｜DSML｜parameter name=\"ply\" string=\"false\">19</｜DSML｜parameter>\n\
                    </｜DSML｜invoke>\n<｜DSML｜invoke name=\"chess__get_board\">\n</｜DSML｜invoke>\n\
                    </｜DSML｜function_calls>";
        let found = leaked(text);
        assert_eq!(
            found[0],
            (String::new(), "chess__make_move".to_string(), Ok(json!({ "token": "z0y_9", "ply": 19 })))
        );
        assert_eq!(found[1], (String::new(), "chess__get_board".to_string(), Ok(json!({}))));
        // Bars and spaces as some servers write them.
        let spaced = "< | DSML | invoke name=\"a__b\"> < | DSML | parameter name=\"x\">1</ | DSML | parameter> </ | DSML | invoke>";
        assert_eq!(leaked(spaced)[0].2, Ok(json!({ "x": "1" })));
        let spaced = "<｜DSML｜ calls> <｜DSML｜ invoke name=\"a__b\"> <｜DSML｜ parameter name=\"x\" string=\"true\">1\
                      </｜DSML｜ parameter> </｜DSML｜ invoke> </｜DSML｜ calls>";
        assert_eq!(leaked(spaced)[0].2, Ok(json!({ "x": "1" })));
        // Other tags are text, and a call that is cut short is not run.
        assert!(leaked("2 < 3, <invoke name=\"a__b\"></invoke> and <b>bold</b>").is_empty());
        assert!(leaked("<｜DSML｜invoke name=\"a__b\"><｜DSML｜parameter name=\"x\">1").is_empty());
    }

    #[test]
    fn a_model_sent_no_tools_is_told_of_them() {
        let told = manual(&[function("chess__make_move", " Plays a move. ", json!({ "type": "object" }))]);
        assert!(told.contains("\n<chess__make_move>: Plays a move.\nArguments (JSON Schema): {\"type\":\"object\"}\n"));
        let provider: Provider = toml::from_str("url = \"https://x.example/v1\"\ntools = \"text\"").unwrap();
        assert_eq!(provider.tools, Tools::Text);
        assert!(toml::from_str::<Provider>("url = \"x\"\ntools = \"maybe\"").is_err());
    }

    #[test]
    fn a_servers_error_is_passed_on() {
        let told = |status, text| format!("{:#}", message(status, text).unwrap_err());
        assert_eq!(told(401, r#"{"error":{"message":"Bad key"}}"#), "the server said 401: Bad key");
        assert_eq!(told(400, r#"[{"error":{"message":"No such model"}}]"#), "the server said 400: No such model");
        assert_eq!(told(400, r#"{"detail":"Model not found"}"#), "the server said 400: Model not found");
        assert_eq!(told(422, r#"{"detail":[{"msg":"field required"}]}"#), "the server said 422");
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
        let past = crate::history::Past { folder: "x".into(), current: None, me: "Ada".into() };
        let reach = Reach { past: Some(past), ..Reach::default() };
        let looking = |provider: &Provider| Api::new(provider.clone(), "", 60, vec![]).unwrap().reach(reach.clone());
        assert_eq!(project::tool_names(&looking(&able).reach), project::PAST_TOOLS);
        let unable = Provider { tools: Tools::None, ..able };
        assert!(looking(&unable).reach.is_empty());
        assert!(Api::new(unable, "", 60, vec![mcp()]).unwrap().connectors().is_empty());
    }

    #[test]
    fn the_tokens_of_an_answer_are_read_whatever_the_server_calls_them() {
        let of = |used: &str| usage(&format!(r#"{{"choices":[],"usage":{used}}}"#));
        let plain = r#"{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}"#;
        assert_eq!(of(plain), Some(Usage { input: 10, cached: 0, output: 3 }));
        let openai = r#"{"prompt_tokens":10,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":8}}"#;
        assert_eq!(of(openai), Some(Usage { input: 10, cached: 8, output: 3 }));
        let deepseek = r#"{"prompt_tokens":10,"completion_tokens":3,"prompt_cache_hit_tokens":4}"#;
        assert_eq!(of(deepseek), Some(Usage { input: 10, cached: 4, output: 3 }));
        let thought_apart = r#"{"prompt_tokens":10,"completion_tokens":3,"total_tokens":40}"#;
        assert_eq!(of(thought_apart), Some(Usage { input: 10, cached: 0, output: 30 }));
        assert_eq!(of("null"), None);
        assert_eq!(usage("{}"), None);
    }

    #[test]
    fn every_round_of_tools_counts() {
        let call = r#"{"content":null,"tool_calls":[{"id":"1","type":"function","function":{"name":"gone","arguments":"{}"}}]}"#;
        let answer = |message: &str, sent: u64| {
            let used = format!(r#"{{"prompt_tokens":{sent},"completion_tokens":2}}"#);
            (200, format!(r#"{{"choices":[{{"message":{message}}}],"usage":{used}}}"#))
        };
        let (url, serving) = serve(vec![answer(call, 10), answer(r#"{"content":"Hi."}"#, 25)]);
        let provider: Provider = toml::from_str(&format!("url = \"{url}\"\nmodel = \"m\"")).unwrap();
        let api = Api::new(provider, "", 10, vec![]).unwrap();
        let answer = api.reply("rules", &Prompt::text("hi"), &AtomicBool::new(false), &Uses::default()).unwrap();
        serving.join().unwrap();
        assert_eq!((answer.text.as_str(), answer.usage), ("Hi.", Some(Usage { input: 35, cached: 0, output: 4 })));
        // What the context held is the last request's alone.
        assert_eq!(answer.held, Some(Held { tokens: 25, window: None }));
    }

    /// A server that gives these answers in turn, a status and a body each, then stops: its
    /// address, and the requests it was sent.
    fn serve(answers: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", server.local_addr().unwrap());
        let serving = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for (status, body) in answers {
                let (mut stream, _) = server.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                // The request is read whole first: closing before that would reset it.
                let (mut request, mut buffer) = (Vec::new(), [0; 4096]);
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    assert!(n > 0, "the request ended early");
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                    let head = head.to_lowercase();
                    if head.starts_with("get ") {
                        break;
                    }
                    let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).unwrap();
                    if body.len() >= length.trim().parse::<usize>().unwrap() {
                        break;
                    }
                }
                asked.push(String::from_utf8(request).unwrap());
                let head = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n");
                write!(stream, "{head}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            }
            asked
        });
        (url, serving)
    }

    /// The body of a request `serve` was sent.
    fn sent(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[test]
    fn claude_is_asked_in_anthropic_s_format() {
        let model = r#"{"id":"m","max_input_tokens":200000,"max_tokens":8000,"capabilities":{"effort":{"high":{"supported":true}}}}"#;
        let call = r#"{"content":[{"type":"thinking","thinking":"Hm.","signature":"s"},{"type":"tool_use","id":"t","name":"gone","input":{}}],"stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":2}}"#;
        let done = r#"{"content":[{"type":"text","text":"Hi."}],"stop_reason":"end_turn","usage":{"input_tokens":5,"cache_read_input_tokens":20,"output_tokens":2}}"#;
        let (url, serving) = serve([model, call, done].map(|body| (200, body.to_string())).to_vec());
        let provider = format!("url = \"{url}\"\nmodel = \"m\"\nkey = \"k\"\napi = \"messages\"");
        let api = Api::new(toml::from_str(&provider).unwrap(), "", 10, vec![]).unwrap().thinking("high");
        let used = Uses::default();
        let answer = api.reply("rules", &Prompt::text("hi"), &AtomicBool::new(false), &used).unwrap();
        let asked = serving.join().unwrap();
        assert_eq!((answer.text.as_str(), answer.thought.as_str()), ("Hi.", "Hm."));
        assert_eq!(answer.usage, Some(Usage { input: 35, cached: 20, output: 4 }));
        assert_eq!(answer.held, Some(Held { tokens: 25, window: Some(200_000) }));
        assert_eq!(used.lock().unwrap().len(), 1);
        assert!(asked[0].starts_with("GET /v1/models/m ") && asked[1].starts_with("POST /v1/messages "));
        let head = asked[1].to_lowercase();
        assert!(head.contains("authorization: bearer k\r\n") && head.contains("anthropic-version: 2026-10-21\r\n"));
        let (first, second) = (sent(&asked[1]), sent(&asked[2]));
        assert_eq!((first["max_tokens"].as_u64(), first["system"].as_str()), (Some(8000), Some("rules")));
        assert_eq!(first["output_config"]["effort"], "high");
        // The thinking goes back as it came, and the tool that is not there is said to have failed.
        assert_eq!(second["messages"][1]["content"][0]["signature"], "s");
        assert_eq!(second["messages"][2]["content"][0]["is_error"], true);
    }

    #[test]
    fn gpt_is_asked_in_the_responses_format_and_without_a_summary_once_refused_one() {
        let refused =
            r#"{"error":{"message":"Unsupported parameter: 'reasoning.summary'","param":"reasoning.summary"}}"#;
        let call = r#"{"status":"completed","error":null,"output":[{"type":"reasoning","id":"r","summary":[],"encrypted_content":"e"},{"type":"function_call","call_id":"c","name":"gone","arguments":"{}"}]}"#;
        let done = r#"{"status":"completed","error":null,"output":[{"type":"message","content":[{"type":"output_text","text":"Hi."}]}]}"#;
        let answers = [(400, refused), (200, call), (200, done), (200, r#"{"data":[]}"#)];
        let (url, serving) = serve(answers.map(|(status, body)| (status, body.to_string())).to_vec());
        let provider = format!("url = \"{url}\"\nmodel = \"m\"\napi = \"responses\"");
        let api = Api::new(toml::from_str(&provider).unwrap(), "", 10, vec![]).unwrap();
        let answer = api.reply("rules", &Prompt::text("hi"), &AtomicBool::new(false), &Uses::default()).unwrap();
        // The last request is for its list of models, made once the reply is in.
        let asked = serving.join().unwrap();
        assert_eq!(answer.text, "Hi.");
        assert!(asked[0].starts_with("POST /v1/responses ") && asked[3].starts_with("GET /v1/models "));
        assert_eq!(sent(&asked[0])["reasoning"]["summary"], "auto");
        assert!(sent(&asked[1]).get("reasoning").is_none());
        let last = sent(&asked[2]);
        assert!(last.get("reasoning").is_none() && last["store"] == false);
        assert_eq!((&last["input"][1]["encrypted_content"], &last["input"][3]["call_id"]), (&json!("e"), &json!("c")));
    }

    #[test]
    fn a_seat_without_a_model_uses_the_providers() {
        let provider: Provider = toml::from_str("url = \"https://x.example/v1\"\nmodel = \"big\"").unwrap();
        assert_eq!(Api::new(provider.clone(), " ", 60, vec![]).unwrap().model, "big");
        assert_eq!(Api::new(provider.clone(), "small", 60, vec![]).unwrap().model, "small");
        let none = Provider { model: String::new(), ..provider };
        assert!(Api::new(none, "", 60, vec![]).is_err());
    }

    #[test]
    fn a_model_s_abilities_are_read_from_ollama_s_description_of_it() {
        let qwen = r#"{"capabilities":["tools","thinking","completion","vision"],"parameters":"temperature 0.7\nnum_ctx                        8192\nstop \"x\"","model_info":{"general.architecture":"qwen3","qwen3.context_length":262144}}"#;
        let able = Abilities { thinks: true, sees: true, tools: true, context: Some(8192), most: Some(262_144) };
        assert_eq!(shown(qwen), Some(able));
        let plain = r#"{"capabilities":["completion","tools"]}"#;
        assert_eq!(shown(plain), Some(Abilities { tools: true, ..Abilities::default() }));
        // An older Ollama, a missing model, or a server that is something else.
        assert_eq!(shown(r#"{"modelfile":"FROM x"}"#), None);
        assert_eq!(shown(r#"{"error":"model 'x' not found"}"#), None);
        assert_eq!(shown("<html>"), None);
    }

    #[test]
    fn only_a_keyless_ollama_address_is_asked_what_a_model_can_do() {
        // Nothing listens on these: a request would be an error, not `None`.
        let limit = Duration::from_millis(200);
        let at = |url: &str, key: &str| -> Provider {
            toml::from_str(&format!("url = \"{url}\"\nkey = \"{key}\"")).unwrap()
        };
        assert_eq!(abilities(&at("http://127.0.0.1:9/v1", "k"), "m", limit).unwrap(), None);
        assert_eq!(abilities(&at("http://127.0.0.1:9/openai", ""), "m", limit).unwrap(), None);
        assert_eq!(abilities(&at("http://127.0.0.1:9/v1", ""), " ", limit).unwrap(), None);
        assert!(abilities(&at("http://127.0.0.1:9/v1", ""), "m", limit).is_err());
    }

    #[test]
    fn what_a_model_takes_is_read_where_a_server_says() {
        let list = r#"{"data":[{"id":"a","context_length":131072},{"id":"models/b","max_model_len":8192},{"id":"c"},{"id":"d","context_length":0},{"id":"e","max_input_tokens":1000000}]}"#;
        let said = [("a".to_string(), 131_072), ("b".to_string(), 8192), ("e".to_string(), 1_000_000)];
        assert_eq!(sizes(list), said);
        assert!(sizes("<html>").is_empty());
        let ps = r#"{"models":[{"name":"gemma3:latest","context_length":65536},{"name":"old:4b"}]}"#;
        assert_eq!(loaded_size(ps, "gemma3"), Some(65_536));
        assert_eq!((loaded_size(ps, "old:4b"), loaded_size(ps, "gone")), (None, None));
    }

    #[test]
    fn a_server_that_did_not_answer_is_asked_for_its_list_again() {
        let server: Provider = toml::from_str("url = \"https://asked-again.example/v1\"").unwrap();
        assert!(!listed_before(&server));
        assert!(listed_before(&server), "not twice at once, nor again once it answered");
        unlisted(&server);
        assert!(!listed_before(&server));
    }

    #[test]
    fn ollama_s_own_addresses_are_asked_for_its_seats_alone() {
        let at = |url: &str, key: &str| -> Provider {
            toml::from_str(&format!("url = \"{url}\"\nkey = \"{key}\"")).unwrap()
        };
        assert!(asks_ollama(&at("http://localhost:11434/v1", ""), true));
        assert!(!asks_ollama(&at("http://localhost:11434/v1", ""), false));
        assert!(!asks_ollama(&at("http://localhost:11434/v1", "k"), true));
        assert!(!asks_ollama(&at("https://x.example/api", ""), true));
    }

    #[test]
    fn thinking_is_sent_only_when_set_to_a_known_effort() {
        assert!(body("m", "", &[], &[]).get("reasoning_effort").is_none());
        assert_eq!(body("m", "none", &[], &[])["reasoning_effort"], "none");
        let provider: Provider = toml::from_str("url = \"https://x.example/v1\"\nmodel = \"big\"").unwrap();
        assert_eq!(Api::new(provider.clone(), "", 60, vec![]).unwrap().thinking(" High ").thinking, "high");
        assert_eq!(Api::new(provider.clone(), "", 60, vec![]).unwrap().thinking("lots").thinking, "");
        // The makers' own formats take more levels, and Claude is never told not to think.
        let kept = |api, level: &str| {
            Api::new(Provider { api, ..provider.clone() }, "", 60, vec![]).unwrap().thinking(level).thinking
        };
        assert_eq!((kept(Format::Chat, "max").as_str(), kept(Format::Messages, "none").as_str()), ("", ""));
        assert_eq!((kept(Format::Responses, "none").as_str(), kept(Format::Messages, "max").as_str()), ("none", "max"));
    }

    #[test]
    fn only_our_loaded_models_are_unloaded() {
        let ps = r#"{"models":[{"name":"qwen3:8b"},{"name":"gemma3:latest"},{"name":"theirs:4b"}]}"#;
        assert_eq!(loaded(ps, &["qwen3:8b", "gemma3"]), ["qwen3:8b", "gemma3:latest"]);
        assert!(loaded("404 page not found", &["qwen3:8b"]).is_empty());
        assert_eq!(ollama_root("http://localhost:11434/v1/"), Some("http://localhost:11434"));
        assert_eq!(ollama_root("https://x.example/api"), None);
        // A seat is Ollama's only when told so: an address that looks like it is not enough.
        let local: Provider = toml::from_str("url = \"http://localhost:11434/v1\"\nmodel = \"m\"").unwrap();
        let api = Api::new(local, "", 60, vec![]).unwrap();
        assert!(!api.ollama && api.ollama(true).ollama);
    }
}
