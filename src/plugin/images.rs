//! Images: pictures a seat describes in its reply (`<image name="...">`), drawn by a server the user
//! picked: ComfyUI, or one with OpenAI's `images/generations`. The seat only writes text: this asks the
//! server, off the window's thread, and what comes back is checked and kept as any attached file.

use super::Plugin;
use crate::api::{agent, answered, keyed, plain};
use crate::attach::{self, Kind};
use crate::config::{Config, Drawer, Images as Settings, Provider, Providers};
use crate::project::Project;
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, mpsc};
use std::time::{Duration, Instant};

pub const ID: &str = "images";
/// Most pictures one reply may ask for.
const MAX_IMAGES: usize = 2;
/// Most characters of one description.
const MAX_CHARS: usize = 4000;
/// How long one picture may take, with the model loaded for it first.
const LIMIT: Duration = Duration::from_secs(300);
/// How long the short questions to a server may take.
const ASK: Duration = Duration::from_secs(20);
/// How long ComfyUI may give no answer, as when it loads a model, before its picture is given up.
const SILENCE: Duration = Duration::from_secs(90);
/// Most bytes read of an answer: a picture in base64 is a third longer than its file.
const MAX_ANSWER: u64 = 40 * 1024 * 1024;

pub struct Images;

/// A picture a seat asked for: the file name it gave, and what is to be on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub name: String,
    pub text: String,
}

/// What became of the pictures of a reply: those drawn, by name, and why any was not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub pictures: Vec<(String, Vec<u8>)>,
    pub refused: Vec<String>,
}

static IMAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<image\s+name\s*=\s*["']([^"'>]*)["']\s*>(.*?)(?:</image(?:\s[^<>]*)?>|$)"#).unwrap()
});

/// Take the `<image name="...">` blocks out of a reply. Returns the rest, the pictures asked for, and why
/// any was left out.
pub fn take(raw: &str) -> (String, Vec<Wanted>, Vec<String>) {
    let (mut wanted, mut refused) = (Vec::new(), Vec::new());
    for found in IMAGE.captures_iter(raw) {
        let (name, text) = (attach::clean_name(&found[1]), found[2].trim());
        if text.is_empty() {
            refused.push(format!("{name} was not drawn: it has no description"));
        } else if text.chars().count() > MAX_CHARS {
            refused.push(format!("{name} was not drawn: its description is over {MAX_CHARS} characters"));
        } else if wanted.len() == MAX_IMAGES {
            refused.push(format!("{name} was not drawn: more than {MAX_IMAGES} pictures in one reply"));
        } else {
            wanted.push(Wanted { name, text: text.into() });
        }
    }
    (IMAGE.replace_all(raw, " ").into_owned(), wanted, refused)
}

/// What draws the pictures, as the settings say.
#[derive(Clone)]
pub struct Artist {
    settings: Settings,
    /// The server of one's own it goes to, for OpenAI's form.
    server: Option<Provider>,
}

impl Artist {
    /// None while the plugin is off.
    pub fn of(config: &Config, providers: &Providers) -> Option<Artist> {
        super::is_on(config, ID).then(|| Artist::with(&config.images, providers))
    }

    fn with(settings: &Settings, providers: &Providers) -> Artist {
        Artist { settings: settings.clone(), server: providers.table(&settings.server).cloned() }
    }

    /// Take the pictures out of a reply and have them drawn. Returns the rest of its text, and what became
    /// of them. `cancel` ends it early, and `begins` is told before the first is drawn.
    pub fn draw_all(&self, raw: &str, cancel: &AtomicBool, begins: &dyn Fn()) -> (String, Drawn) {
        let (rest, wanted, refused) = take(raw);
        let mut drawn = Drawn { refused, ..Drawn::default() };
        if !wanted.is_empty() {
            begins();
        }
        for picture in wanted {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            match self.draw(&picture.text, cancel).and_then(|bytes| checked(&picture.name, bytes)) {
                Ok(done) => drawn.pictures.push(done),
                Err(why) => drawn.refused.push(format!("{} was not drawn: {why:#}", picture.name)),
            }
        }
        (rest, drawn)
    }

    fn draw(&self, text: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
        match self.settings.kind {
            Drawer::Comfyui => self.comfyui(text, cancel),
            // The request blocks, so it runs beside this thread, which watches `cancel`. The server may still
            // finish a picture it has begun: there is no way to tell it.
            Drawer::Openai => {
                let ((done, result), stopped) = (mpsc::channel(), Arc::new(AtomicBool::new(false)));
                let (artist, text, stop) = (self.clone(), text.to_string(), stopped.clone());
                std::thread::spawn(move || drop(done.send(artist.openai(&text, &stop))));
                loop {
                    match result.recv_timeout(Duration::from_millis(50)) {
                        Ok(drawn) => return drawn,
                        Err(mpsc::RecvTimeoutError::Disconnected) => bail!("the request was dropped"),
                        Err(mpsc::RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                            stopped.store(true, Ordering::Relaxed);
                            bail!("stopped");
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            }
        }
    }

    /// The models to pick from.
    fn models(&self) -> Result<Vec<String>> {
        match self.settings.kind {
            Drawer::Openai => crate::api::models(&self.server()?, ASK),
            Drawer::Comfyui => {
                let mut response =
                    agent(ASK).get(format!("{}/models/checkpoints", self.root()?)).call().map_err(plain)?;
                let status = response.status().as_u16();
                let text = response.body_mut().read_to_string().map_err(plain)?;
                serde_json::from_value(answered(status, &text)?).context("ComfyUI sent no list of models")
            }
        }
    }

    fn server(&self) -> Result<Provider> {
        ensure!(!self.settings.server.is_empty(), "no server is picked in Settings, Plugins, Images");
        let server = self.server.clone().with_context(|| format!("there is no server [{}]", self.settings.server))?;
        let server = server.expanded()?;
        ensure!(server.url.starts_with("http"), "its url in providers.toml is not a web address");
        Ok(server)
    }

    /// ComfyUI's address.
    fn root(&self) -> Result<&str> {
        let root = self.settings.address.trim().trim_end_matches('/');
        ensure!(
            root.starts_with("http://") || root.starts_with("https://"),
            "the address of ComfyUI does not start with http://"
        );
        Ok(root)
    }

    /// OpenAI's `images/generations`. The picture is asked for in the answer itself: an address the server
    /// names is never fetched. GPT's image models refuse to be told so, as they do nothing else.
    fn openai(&self, text: &str, stop: &AtomicBool) -> Result<Vec<u8>> {
        let server = self.server()?;
        let model = self.settings.model.trim();
        ensure!(!model.is_empty(), "no model is picked in Settings, Plugins, Images");
        let mut body = json!({ "model": model, "prompt": text, "n": 1 });
        if let Some((wide, high)) = self.settings.sides()? {
            body["size"] = format!("{wide}x{high}").into();
        }
        if !model.contains("gpt-image") {
            body["response_format"] = "b64_json".into();
        }
        let url = format!("{}/images/generations", server.url.trim_end_matches('/'));
        let send = |body: &Value| -> Result<(u16, String)> {
            let mut response = keyed(agent(LIMIT).post(&url), &server).send_json(body).map_err(plain)?;
            let status = response.status().as_u16();
            Ok((status, response.body_mut().with_config().limit(MAX_ANSWER).read_to_string().map_err(plain)?))
        };
        let (mut status, mut said) = send(&body)?;
        // A request that is refused draws nothing, so asking again costs nothing.
        if (400..500).contains(&status) && said.contains("response_format") && body["response_format"].is_string() {
            ensure!(!stop.load(Ordering::Relaxed), "stopped");
            body.as_object_mut().unwrap().remove("response_format");
            (status, said) = send(&body)?;
        }
        let answer = answered(status, &said)?;
        let first = &answer["data"][0];
        let Some(picture) = first["b64_json"].as_str() else {
            ensure!(first["url"].is_null(), "the server sent the address of a picture, not the picture");
            bail!("the server sent no picture");
        };
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(picture.trim()).context("the picture could not be read")
    }

    /// ComfyUI: the workflow is queued, then looked for among what is done until it is there.
    fn comfyui(&self, text: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
        let root = self.root()?;
        let agent = agent(ASK);
        let seed = fresh_seed();
        let graph = workflow(&self.settings, text, seed)?;
        let mut response = agent.post(format!("{root}/prompt")).send_json(json!({ "prompt": graph })).map_err(plain)?;
        let status = response.status().as_u16();
        let said = response.body_mut().read_to_string().map_err(plain)?;
        let answer: Value = serde_json::from_str(&said).unwrap_or(Value::Null);
        if let Some(why) = refusal(&answer) {
            bail!("ComfyUI refused the workflow: {why}");
        }
        let answer = answered(status, &said)?;
        let id = answer["prompt_id"].as_str().context("ComfyUI did not take the workflow")?;
        ensure!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "ComfyUI did not take the workflow");
        let ask = |path: &str| -> Result<Value> {
            let mut response = agent.get(format!("{root}/{path}")).call().map_err(plain)?;
            let status = response.status().as_u16();
            answered(status, &response.body_mut().read_to_string().map_err(plain)?)
        };
        // Not left drawing for nobody. Only this picture is stopped, never another program's: an older ComfyUI
        // interrupts whatever runs, so it is told to only while that is this one.
        let stop = || {
            let _ = agent.post(format!("{root}/queue")).send_json(json!({ "delete": [id] }));
            let running = ask("queue").unwrap_or_default();
            if running["queue_running"].as_array().is_some_and(|all| all.iter().any(|job| job[1] == id)) {
                let _ = agent.post(format!("{root}/interrupt")).send_json(json!({ "prompt_id": id }));
            }
        };
        let until = Instant::now() + LIMIT;
        let mut answers = Instant::now();
        let picture = loop {
            if cancel.load(Ordering::Relaxed) {
                stop();
                bail!("stopped");
            }
            if Instant::now() > until {
                stop();
                bail!("it took over {} minutes", LIMIT.as_secs() / 60);
            }
            match ask(&format!("history/{id}")) {
                Ok(history) => {
                    answers = Instant::now();
                    if let Some(picture) = done(&history[id])? {
                        break picture;
                    }
                }
                // Busy, or away for a moment.
                Err(_) if answers.elapsed() < SILENCE => {}
                Err(why) => {
                    stop();
                    return Err(why);
                }
            }
            std::thread::sleep(Duration::from_millis(400));
        };
        let of = |name: &str| picture[name].as_str().unwrap_or_default().to_string();
        let mut response = agent
            .get(format!("{root}/view"))
            .query("filename", of("filename"))
            .query("subfolder", of("subfolder"))
            .query("type", of("type"))
            .call()
            .map_err(plain)?;
        ensure!(response.status().is_success(), "ComfyUI said {} for the picture", response.status().as_u16());
        response.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map_err(plain)
    }
}

/// A number no other picture is likely to have had, from the random keys of a `HashMap`.
fn fresh_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish() >> 32
}

/// Whether what came is a picture the app keeps, under the name asked for with the ending its bytes say.
fn checked(name: &str, bytes: Vec<u8>) -> Result<(String, Vec<u8>)> {
    let Some(Kind::Image(mime)) = attach::kind_of(&bytes) else { bail!("what the server sent is not a picture") };
    let end = mime.trim_start_matches("image/").replace("jpeg", "jpg");
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    let most = attach::MAX_IMAGE_BYTES;
    ensure!(bytes.len() <= most, "it came, but is over {}, the most that is kept", attach::size(most as u64));
    let upload = attach::upload(&format!("{stem}.{end}"), bytes)?;
    Ok((upload.name, upload.bytes))
}

/// Why ComfyUI did not take a workflow: what it says of it as a whole, and of the first node at fault.
fn refusal(answer: &Value) -> Option<String> {
    let error = &answer["error"];
    let whole = error["message"].as_str().or(error.as_str())?;
    let nodes = answer["node_errors"].as_object().into_iter().flatten();
    let node = nodes.filter_map(|(_, node)| {
        let first = &node["errors"][0];
        Some(format!("{} ({})", first["message"].as_str()?, first["details"].as_str().unwrap_or_default()))
    });
    let why = [whole.to_string()].into_iter().chain(node.take(1)).collect::<Vec<_>>().join(": ");
    Some(why.chars().take(300).collect())
}

/// The picture in what ComfyUI has of a workflow, once it is done. None while it is not. What a node only
/// previews (`temp`) counts where nothing was saved.
fn done(entry: &Value) -> Result<Option<Value>> {
    if entry["status"]["status_str"] == "error" {
        let messages = entry["status"]["messages"].as_array().into_iter().flatten();
        let why = messages.filter(|m| m[0] == "execution_error").find_map(|m| m[1]["exception_message"].as_str());
        let why: String = why.unwrap_or("it did not say why").trim().chars().take(300).collect();
        bail!("ComfyUI failed: {why}");
    }
    let Some(outputs) = entry["outputs"].as_object() else { return Ok(None) };
    let pictures = || outputs.values().filter_map(|node| node["images"].as_array()).flatten();
    match pictures().find(|p| p["type"] == "output").or_else(|| pictures().next()) {
        Some(picture) => Ok(Some(picture.clone())),
        None if entry["status"]["completed"] == false => Ok(None),
        None => bail!("the workflow ended without a picture"),
    }
}

/// The workflow ComfyUI is sent: the user's own with its words filled in, or without one the plain
/// steps from a checkpoint to a picture.
fn workflow(settings: &Settings, text: &str, seed: u64) -> Result<Value> {
    let (wide, high) = settings.sides()?.unwrap_or((1024, 1024));
    if !settings.workflow.trim().is_empty() {
        let mut graph: Value = serde_json::from_str(&settings.workflow).context("the workflow is not JSON")?;
        ensure!(
            graph.as_object().is_some_and(|nodes| nodes.values().any(|node| node["class_type"].is_string())),
            "the workflow is not in ComfyUI's API format: export it with Export (API)"
        );
        ensure!(settings.workflow.contains("{prompt}"), "the workflow has no {{prompt}} for the description to go in");
        let words = [
            ("{prompt}", Value::from(text)),
            ("{negative}", Value::from(settings.negative.trim())),
            ("{model}", Value::from(settings.checkpoint.trim())),
            ("{width}", wide.into()),
            ("{height}", high.into()),
            ("{seed}", seed.into()),
        ];
        fill(&mut graph, &words);
        return Ok(graph);
    }
    let model = settings.checkpoint.trim();
    ensure!(!model.is_empty(), "no model is picked in Settings, Plugins, Images");
    Ok(json!({
        "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": model } },
        "2": { "class_type": "CLIPTextEncode", "inputs": { "text": text, "clip": ["1", 1] } },
        "3": { "class_type": "CLIPTextEncode", "inputs": { "text": settings.negative.trim(), "clip": ["1", 1] } },
        "4": { "class_type": "EmptyLatentImage", "inputs": { "width": wide, "height": high, "batch_size": 1 } },
        "5": { "class_type": "KSampler", "inputs": {
            "model": ["1", 0], "positive": ["2", 0], "negative": ["3", 0], "latent_image": ["4", 0],
            "seed": seed, "steps": settings.steps, "cfg": settings.cfg,
            "sampler_name": "dpmpp_2m", "scheduler": "karras", "denoise": 1.0,
        } },
        "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["1", 2] } },
        "7": { "class_type": "SaveImage", "inputs": { "images": ["6", 0], "filename_prefix": "roundtable" } },
    }))
}

/// Put the words in every text of a workflow. One that is a text of its own keeps its kind, so that
/// `"{seed}"` becomes a number. In one pass: what a description holds is never filled in again.
fn fill(value: &mut Value, words: &[(&str, Value)]) {
    match value {
        Value::Array(all) => all.iter_mut().for_each(|each| fill(each, words)),
        Value::Object(all) => all.values_mut().for_each(|each| fill(each, words)),
        Value::String(text) => {
            if let Some((_, whole)) = words.iter().find(|(word, _)| text == word) {
                *value = whole.clone();
                return;
            }
            let (mut out, mut rest) = (String::new(), text.as_str());
            while let Some(at) = rest.find('{') {
                out.push_str(&rest[..at]);
                rest = &rest[at..];
                match words.iter().find(|(word, _)| rest.starts_with(word)) {
                    Some((word, filled)) => {
                        out.push_str(&filled.as_str().map_or_else(|| filled.to_string(), String::from));
                        rest = &rest[word.len()..];
                    }
                    None => {
                        out.push('{');
                        rest = &rest[1..];
                    }
                }
            }
            *text = out + rest;
        }
        _ => {}
    }
}

impl Plugin for Images {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Images"
    }

    fn about(&self) -> &'static str {
        "Seats send you pictures: they describe one, and an image server of yours draws it."
    }

    fn icon(&self) -> &'static str {
        "lucide/image"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["conversations"]
    }

    fn since(&self) -> &'static str {
        "0.26.0"
    }

    fn needs(&self) -> &'static str {
        "ComfyUI, or a server that draws pictures the way OpenAI's does"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Every seat can do it, whatever its model: it writes a description, and the picture is on its reply.",
            "ComfyUI on this computer or another, with a model of yours or a whole workflow.",
            "Or a server under Settings, Servers that has OpenAI's images/generations.",
            "A reply is shown once its pictures are drawn, at most two of them. Stopping it stops the drawing, though a server like OpenAI's may finish a picture it has begun.",
            "The descriptions go to the image server as they are written, those in private replies too.",
        ]
    }

    /// `models`: what the server offers. `try`: a picture of `text`, in base64. Both with the settings as they
    /// are on the page, which may not be saved yet.
    fn command(&self, config: &Config, _: &[Project], name: &str, arguments: Value) -> Result<Value> {
        let settings: Settings = serde_json::from_value(arguments["images"].clone())?;
        let artist = Artist::with(&settings, &Providers::load(&config.base)?);
        match name {
            "models" => Ok(json!(artist.models()?)),
            "try" => {
                let text = arguments["text"].as_str().unwrap_or_default().trim();
                ensure!(!text.is_empty(), "write what is to be on the picture first");
                let (_, bytes) = checked("try", artist.draw(text, &AtomicBool::new(false))?)?;
                Ok(json!(crate::backend::base64(&bytes)))
            }
            _ => bail!("there is no command {name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot much of one";

    /// A server that gives these answers in turn, then stops: its address, and the requests it was sent.
    fn serve(answers: Vec<(u16, Vec<u8>)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let serving = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for (status, body) in answers {
                let (mut stream, _) = server.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let (mut request, mut buffer) = (Vec::new(), [0; 4096]);
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    assert!(n > 0, "the request ended early");
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                    let head = head.to_lowercase();
                    let length = head.lines().find_map(|l| l.strip_prefix("content-length:"));
                    if body.len() >= length.map_or(0, |l| l.trim().parse::<usize>().unwrap()) {
                        break;
                    }
                }
                asked.push(String::from_utf8(request).unwrap());
                write!(stream, "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len())
                    .unwrap();
                stream.write_all(&body).unwrap();
            }
            asked
        });
        (url, serving)
    }

    /// The JSON a request carried.
    fn sent(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    fn said(status: u16, body: Value) -> (u16, Vec<u8>) {
        (status, body.to_string().into_bytes())
    }

    fn comfy(address: String) -> Artist {
        Artist {
            settings: Settings { address, checkpoint: "sdxl.safetensors".into(), ..Settings::default() },
            server: None,
        }
    }

    fn openai(url: &str, model: &str) -> Artist {
        let settings =
            Settings { kind: Drawer::Openai, server: "draws".into(), model: model.into(), ..Settings::default() };
        let text = format!("[draws]\nurl = \"{url}/v1\"\nkey = \"secret\"");
        Artist::with(&settings, &toml::from_str(&text).unwrap())
    }

    #[test]
    fn pictures_are_taken_out_of_a_reply() {
        let (rest, wanted, refused) = take("Here. <image name=\"../a cabin.png\">\nA cabin in snow\n</image> Nice?");
        assert_eq!((rest.as_str(), refused.len()), ("Here.   Nice?", 0));
        assert_eq!(wanted, [Wanted { name: "a cabin.png".into(), text: "A cabin in snow".into() }]);
        // One left open runs to the end.
        assert_eq!(take("<image name='b'>A bar").1[0].text, "A bar");
        let (_, wanted, refused) = take(&"<image name=\"x\">x</image>".repeat(MAX_IMAGES + 1));
        assert_eq!((wanted.len(), refused.len()), (MAX_IMAGES, 1));
        let long = format!("<image name=\"x\"> </image><image name=\"y\">{}</image>", "a".repeat(MAX_CHARS + 1));
        assert_eq!((take(&long).1.len(), take(&long).2.len()), (0, 2));
        assert_eq!(take("No picture.").0, "No picture.");
    }

    #[test]
    fn comfyui_is_asked_until_the_picture_is_there() {
        let picture = json!({ "filename": "r 1.png", "subfolder": "", "type": "output" });
        let finished =
            json!({ "ab-1": { "outputs": { "7": { "images": [picture] } }, "status": { "completed": true } } });
        let (url, serving) = serve(vec![
            said(200, json!({ "prompt_id": "ab-1", "node_errors": {} })),
            said(502, json!({})),
            said(200, finished),
            (200, PNG.to_vec()),
        ]);
        let reply = "Look. <image name=\"cabin.jpg\">A cabin</image>";
        let (rest, drawn) = comfy(url).draw_all(reply, &AtomicBool::new(false), &|| {});
        assert_eq!((rest.trim(), drawn.refused.len()), ("Look.", 0), "{drawn:?}");
        // Named by what it is, not by what it was called.
        assert_eq!(drawn.pictures, [("cabin.png".to_string(), PNG.to_vec())]);
        let asked = serving.join().unwrap();
        assert!(asked[0].starts_with("POST /prompt "), "{}", asked[0]);
        assert_eq!(sent(&asked[0])["prompt"]["2"]["inputs"]["text"], "A cabin");
        assert!(asked[2].starts_with("GET /history/ab-1 "));
        assert!(asked[3].starts_with("GET /view?filename=r%201.png&"), "{}", asked[3]);
    }

    #[test]
    fn a_stopped_reply_stops_its_own_picture_alone() {
        let running = json!({ "queue_running": [[3, "ab-1"]], "queue_pending": [] });
        let (url, serving) = serve(vec![
            said(200, json!({ "prompt_id": "ab-1" })),
            said(200, json!({})),
            said(200, running),
            said(200, json!({})),
        ]);
        assert_eq!(comfy(url).draw("A cabin", &AtomicBool::new(true)).unwrap_err().to_string(), "stopped");
        let asked = serving.join().unwrap();
        assert!(asked[1].starts_with("POST /queue ") && asked[3].starts_with("POST /interrupt "));
        assert_eq!((sent(&asked[1]), sent(&asked[3])), (json!({ "delete": ["ab-1"] }), json!({ "prompt_id": "ab-1" })));
    }

    #[test]
    fn why_comfyui_drew_nothing_is_told() {
        let errors = json!([{ "message": "Value not in list", "details": "ckpt_name: 'x'" }]);
        let refused = json!({ "error": { "message": "Prompt outputs failed validation" }, "node_errors": { "1": { "errors": errors } } });
        let (url, serving) = serve(vec![said(400, refused)]);
        let (_, drawn) = comfy(url).draw_all("<image name=\"a.png\">A</image>", &AtomicBool::new(false), &|| {});
        let why = "a.png was not drawn: ComfyUI refused the workflow: Prompt outputs failed validation: \
                   Value not in list (ckpt_name: 'x')";
        assert_eq!(drawn.refused, [why]);
        serving.join().unwrap();
        let messages =
            json!([["execution_start", {}], ["execution_error", { "exception_message": "out of memory\n" }]]);
        let failed = done(&json!({ "outputs": {}, "status": { "status_str": "error", "messages": messages } }));
        assert_eq!(failed.unwrap_err().to_string(), "ComfyUI failed: out of memory");
        assert!(done(&json!({ "outputs": {}, "status": { "completed": true } })).is_err());
        assert!(done(&Value::Null).unwrap().is_none());
    }

    #[test]
    fn a_workflow_of_ones_own_is_filled_in_once() {
        let own = r#"{ "3": { "class_type": "KSampler", "inputs": { "seed": "{seed}", "note": "{width}x{height} {x}" } },
                       "6": { "class_type": "CLIPTextEncode", "inputs": { "text": "photo, {prompt}" } } }"#;
        let settings = Settings { workflow: own.into(), ..Settings::default() };
        let graph = workflow(&settings, "a \"sign\" with {seed}", 7).unwrap();
        assert_eq!(graph["3"]["inputs"], json!({ "seed": 7, "note": "1024x1024 {x}" }));
        assert_eq!(graph["6"]["inputs"]["text"], "photo, a \"sign\" with {seed}");
        let of = |text: &str| workflow(&Settings { workflow: text.into(), ..Settings::default() }, "a", 7);
        assert!(of("{").unwrap_err().to_string().contains("not JSON"));
        assert!(of(r#"{ "nodes": [], "links": [] }"#).unwrap_err().to_string().contains("API format"));
        assert!(of(r#"{ "1": { "class_type": "A" } }"#).unwrap_err().to_string().contains("no {prompt}"));
        assert!(of("").unwrap_err().to_string().contains("no model"));
    }

    #[test]
    fn a_server_like_openais_sends_the_picture_in_its_answer() {
        let picture = json!({ "data": [{ "b64_json": crate::backend::base64(PNG) }] });
        let (url, serving) = serve(vec![said(200, picture.clone())]);
        let never = AtomicBool::new(false);
        assert_eq!(openai(&url, "gpt-image-9").draw("A cabin", &never).unwrap(), PNG);
        let asked = serving.join().unwrap().remove(0);
        assert!(asked.starts_with("POST /v1/images/generations ") && asked.contains("Bearer secret"), "{asked}");
        let body = json!({ "model": "gpt-image-9", "prompt": "A cabin", "n": 1, "size": "1024x1024" });
        assert_eq!(sent(&asked), body);

        // One that does not know the field is asked again without it.
        let unknown = json!({ "error": { "message": "Unknown parameter: 'response_format'." } });
        let (url, serving) = serve(vec![said(400, unknown), said(200, picture)]);
        assert_eq!(openai(&url, "other").draw("A cabin", &never).unwrap(), PNG);
        let asked = serving.join().unwrap();
        assert!(asked[0].contains("b64_json") && !asked[1].contains("b64_json"));

        // An address is not followed.
        let (url, serving) = serve(vec![said(200, json!({ "data": [{ "url": "http://localhost:1/a.png" }] }))]);
        assert!(openai(&url, "other").draw("A cabin", &never).unwrap_err().to_string().contains("the address"));
        serving.join().unwrap();
    }

    #[test]
    fn another_programs_picture_is_not_interrupted() {
        let running = json!({ "queue_running": [[3, "other"]] });
        let answers = vec![said(200, json!({ "prompt_id": "ab-1" })), said(200, json!({})), said(200, running)];
        let (url, serving) = serve(answers);
        assert!(comfy(url).draw("A cabin", &AtomicBool::new(true)).is_err());
        assert!(serving.join().unwrap()[2].starts_with("GET /queue "));
    }

    #[test]
    fn a_size_that_cannot_be_read_is_told_of() {
        let of = |size: &str| Settings { size: size.into(), ..Settings::default() }.sides();
        assert_eq!((of("832 x 1216").unwrap(), of(" ").unwrap()), (Some((832, 1216)), None));
        for size in ["1024", "1024 by 1024", "5000x5000", "0x0"] {
            assert!(of(size).unwrap_err().to_string().contains(size), "{size}");
        }
    }

    #[test]
    fn only_a_picture_is_kept() {
        assert!(checked("a.png", b"<html>".to_vec()).is_err());
        assert!(checked("a.png", vec![]).is_err());
        assert_eq!(checked("a", b"\xff\xd8\xff-".to_vec()).unwrap().0, "a.jpg");
    }

    #[test]
    fn nothing_is_drawn_while_the_plugin_is_off() {
        let mut config = Config::default();
        assert!(Artist::of(&config, &Providers::default()).is_none());
        config.plugins.insert(ID.into(), true);
        assert!(Artist::of(&config, &Providers::default()).is_some());
    }
}
