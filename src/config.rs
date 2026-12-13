//! Settings, read from `roundtable.toml`. Every field is optional.

use crate::turns::Who;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Most model replies after one thing Kriss says, before control returns to Kriss.
    pub reply_cap: u32,
    /// Language the models are told to answer in. Kokoro has no Norwegian voice.
    pub reply_language: String,
    /// Seconds before a model request is abandoned.
    pub request_timeout_secs: u64,
    /// Loudness of the voices, in percent.
    pub volume: u32,
    /// Microphone and sound switches, kept as they were left.
    pub mic: bool,
    pub sound: bool,
    /// Size of text and controls, in percent.
    pub zoom: u32,
    /// Whether a message is drawn in its speaker's colour, or only the name.
    pub colour_messages: bool,
    /// Coloured dots in the conversation list for the models that took part.
    pub list_dots: bool,
    /// Kriss's own colour in the window, as red, green, blue.
    pub colour: [u8; 3],
    /// Kriss's own words, added to what every model is told.
    pub instructions: String,
    pub stt: Stt,
    pub kokoro: Kokoro,
    pub claude: Seat,
    pub gpt: Seat,
    pub grok: Seat,
    /// Folder that relative paths are resolved against. Not read from the file.
    #[serde(skip)]
    pub base: PathBuf,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Stt {
    pub model: PathBuf,
    /// Languages Kriss speaks. One entry forces it; several lets Whisper pick among them.
    pub languages: Vec<String>,
    /// Silence that ends an utterance.
    pub silence_ms: u32,
    /// Loudness (RMS, 0-1) below which the mic is treated as silent.
    pub threshold: f32,
    pub threads: i32,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Kokoro {
    pub model: PathBuf,
    pub tokenizer: PathBuf,
    pub voices: PathBuf,
    pub espeak: PathBuf,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Seat {
    /// Whether this model takes part in the call.
    pub enabled: bool,
    /// Model passed to the CLI. Empty uses the CLI's own default.
    pub model: String,
    /// Voice engine. Only "kokoro" exists so far.
    pub engine: String,
    pub voice: String,
    pub speed: f32,
    /// Kriss's own words for this model alone, on top of the ones for everyone.
    pub instructions: String,
    /// This model's colour in the window, as red, green, blue.
    pub colour: [u8; 3],
}

/// High enough for two models to play a whole board game, a move per reply.
pub const MAX_REPLY_CAP: u32 = 300;
/// The sizes the window can be drawn at, in percent.
pub const ZOOM: std::ops::RangeInclusive<u32> = 75..=200;

/// The MCP servers models may use, from `connectors.toml`. That file holds keys, so it is not
/// in git and the settings window never writes it. `connectors.example.toml` shows the format.
#[derive(Deserialize, Default)]
#[serde(transparent)]
pub struct Connectors(BTreeMap<String, Connector>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connector {
    url: String,
    /// The only tools of this server a model may call.
    tools: Vec<String>,
    /// Headers every model sends.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// A model takes part only if it has a table here; its headers (its own key) go on top.
    claude: Option<BTreeMap<String, String>>,
    gpt: Option<BTreeMap<String, String>>,
    grok: Option<BTreeMap<String, String>>,
}

/// One connector as one model uses it.
#[derive(Clone, PartialEq, Debug)]
pub struct Mcp {
    pub name: String,
    pub url: String,
    pub tools: Vec<String>,
    pub headers: BTreeMap<String, String>,
}

impl Connectors {
    /// Reads `connectors.toml` from the settings folder. No file means no connectors.
    pub fn load(base: &Path) -> Result<Connectors> {
        let file = base.join("connectors.toml");
        if !file.is_file() {
            return Ok(Connectors::default());
        }
        Connectors::parse(&std::fs::read_to_string(&file)?).with_context(|| format!("in {}", file.display()))
    }

    fn parse(text: &str) -> Result<Connectors> {
        let connectors: Connectors = toml::from_str(text)?;
        // Names end up in command lines and config keys, so they stay plain.
        let plain = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        for (name, connector) in &connectors.0 {
            anyhow::ensure!(plain(name), "connector name \"{name}\" may only have letters, digits and _");
            for tool in &connector.tools {
                anyhow::ensure!(plain(tool), "tool name \"{tool}\" of {name} may only have letters, digits and _");
            }
        }
        Ok(connectors)
    }

    /// The connectors this model may use, with its own headers.
    pub fn for_seat(&self, who: Who) -> Vec<Mcp> {
        let mut out = Vec::new();
        for (name, connector) in &self.0 {
            let own = match who {
                Who::Claude => &connector.claude,
                Who::Gpt => &connector.gpt,
                Who::Grok => &connector.grok,
            };
            if let Some(own) = own {
                let mut headers = connector.headers.clone();
                headers.extend(own.clone());
                out.push(Mcp {
                    name: name.clone(),
                    url: connector.url.clone(),
                    tools: connector.tools.clone(),
                    headers,
                });
            }
        }
        out
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            reply_cap: 4,
            reply_language: "English".into(),
            request_timeout_secs: 60,
            volume: 100,
            mic: true,
            sound: true,
            zoom: 100,
            colour_messages: false,
            list_dots: true,
            colour: [255, 255, 255],
            instructions: String::new(),
            stt: Stt::default(),
            kokoro: Kokoro::default(),
            claude: Seat { voice: "bf_emma".into(), colour: [224, 138, 92], ..Seat::default() },
            gpt: Seat { voice: "af_heart".into(), colour: [64, 176, 140], ..Seat::default() },
            grok: Seat { voice: "af_bella".into(), colour: [155, 135, 245], ..Seat::default() },
            base: PathBuf::new(),
        }
    }
}

impl Default for Stt {
    fn default() -> Self {
        Stt {
            model: "models/ggml-large-v3-turbo.bin".into(),
            languages: vec!["en".into(), "no".into()],
            silence_ms: 900,
            threshold: 0.012,
            threads: 8,
        }
    }
}

impl Default for Kokoro {
    fn default() -> Self {
        Kokoro {
            model: "models/kokoro.onnx".into(),
            tokenizer: "models/tokenizer.json".into(),
            voices: "models/voices".into(),
            espeak: "espeak-ng".into(),
        }
    }
}

impl Default for Seat {
    fn default() -> Self {
        Seat {
            enabled: true,
            model: String::new(),
            engine: "kokoro".into(),
            voice: String::new(),
            speed: 1.0,
            instructions: String::new(),
            colour: [200, 200, 200],
        }
    }
}

impl Config {
    /// Looks for `roundtable.toml` or a `models` folder in the working directory, then beside
    /// the executable and up to three folders above it, then in the source folder.
    pub fn load() -> Result<Config> {
        let mut places = vec![std::env::current_dir()?];
        if let Ok(exe) = std::env::current_exe() {
            places.extend(exe.ancestors().skip(1).take(4).map(Path::to_path_buf));
        }
        // Last resort: the folder this was built from, since build output lives elsewhere.
        places.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        let base = places
            .iter()
            .find(|p| p.join("roundtable.toml").is_file() || p.join("models").is_dir())
            .cloned()
            .unwrap_or_else(|| places[0].clone());
        let file = base.join("roundtable.toml");
        let mut config: Config = if file.is_file() {
            let text = std::fs::read_to_string(&file)?;
            Config::parse(&text).with_context(|| format!("in {}", file.display()))?
        } else {
            Config::default()
        };
        config.reply_cap = config.reply_cap.clamp(1, MAX_REPLY_CAP);
        config.volume = config.volume.min(100);
        config.zoom = config.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        config.base = base;
        Ok(config)
    }

    /// Reads settings. What the text leaves out is the default for its own place: a seat
    /// with no colour keeps that seat's colour, not the grey every seat starts from.
    pub fn parse(text: &str) -> Result<Config> {
        let mut whole = toml::Table::try_from(Config::default())?;
        overlay(&mut whole, text.parse()?);
        Ok(whole.try_into()?)
    }

    /// Writes the settings back to `roundtable.toml`. Comments in the file are not kept.
    pub fn save(&self) -> Result<()> {
        let file = self.base.join("roundtable.toml");
        std::fs::write(&file, toml::to_string(self)?).with_context(|| format!("writing {}", file.display()))
    }

    /// Names of the voice files in the voices folder.
    pub fn voices(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path(&self.kokoro.voices))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "bin"))
            .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
            .collect();
        names.sort();
        names
    }

    pub fn seat(&self, who: Who) -> &Seat {
        match who {
            Who::Claude => &self.claude,
            Who::Gpt => &self.gpt,
            Who::Grok => &self.grok,
        }
    }

    pub fn seat_mut(&mut self, who: Who) -> &mut Seat {
        match who {
            Who::Claude => &mut self.claude,
            Who::Gpt => &mut self.gpt,
            Who::Grok => &mut self.grok,
        }
    }

    /// What Kriss wrote for every model, then what he wrote for this one.
    pub fn instructions_for(&self, who: Who) -> String {
        [&self.instructions, &self.seat(who).instructions]
            .map(|text| text.trim())
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The models taking part, in seating order.
    pub fn enabled(&self) -> Vec<Who> {
        Who::ALL.into_iter().filter(|who| self.seat(*who).enabled).collect()
    }

    pub fn path(&self, relative: &Path) -> PathBuf {
        self.base.join(relative)
    }
}

/// Puts every value of `from` into `onto`, table by table, leaving what `from` lacks.
fn overlay(onto: &mut toml::Table, from: toml::Table) {
    for (key, value) in from {
        match (onto.get_mut(&key), value) {
            (Some(toml::Value::Table(kept)), toml::Value::Table(new)) => overlay(kept, new),
            (_, value) => drop(onto.insert(key, value)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_load_back_unchanged() {
        let mut config = Config { reply_cap: 7, ..Config::default() };
        config.gpt.voice = "af_bella".into();
        config.grok.enabled = false;
        config.sound = false;
        config.zoom = 125;
        config.colour = [1, 2, 3];
        config.gpt.colour = [4, 5, 6];
        config.colour_messages = true;
        config.list_dots = false;
        config.instructions = "Be blunt.\nKeep chess chat to the move.".into();
        config.stt.languages = vec!["no".into()];
        config.grok.instructions = "Be the sceptic.".into();
        assert_eq!(config.instructions_for(Who::Grok), "Be blunt.\nKeep chess chat to the move.\nBe the sceptic.");
        assert_eq!(config.instructions_for(Who::Gpt), config.instructions);
        let loaded = Config::parse(&toml::to_string(&config).unwrap()).unwrap();
        assert!(loaded == config);
        assert_eq!(loaded.enabled(), [Who::Claude, Who::Gpt]);
    }

    #[test]
    fn a_seat_keeps_its_own_defaults_for_what_the_file_leaves_out() {
        let config =
            Config::parse("[claude]\nspeed = 1.2\n\n[grok]\ncolour = [1, 2, 3]\n\n[stt]\nthreads = 2").unwrap();
        let shipped = Config::default();
        assert_eq!(config.claude.speed, 1.2);
        assert_eq!((config.claude.colour, &config.claude.voice), (shipped.claude.colour, &shipped.claude.voice));
        assert_eq!((config.grok.colour, &config.grok.voice), ([1, 2, 3], &shipped.grok.voice));
        assert!(config.gpt == shipped.gpt);
        assert_eq!((config.stt.threads, config.stt.silence_ms), (2, shipped.stt.silence_ms));
        // A setting that does not exist is still refused.
        assert!(Config::parse("[claude]\ncolor = [1, 2, 3]").is_err());
    }

    #[test]
    fn each_model_gets_its_own_connector_headers() {
        let connectors = Connectors::parse(include_str!("../connectors.example.toml")).unwrap();
        let claude = connectors.for_seat(Who::Claude);
        let gpt = connectors.for_seat(Who::Gpt);
        // Sorted by name: casino, then chess.
        assert_eq!(claude.len(), 2);
        assert_eq!((claude[1].name.as_str(), claude[1].url.as_str()), ("chess", "https://chess.roste.org/mcp"));
        assert!(claude[1].tools.contains(&"make_move".to_string()));
        assert_eq!(claude[1].headers["X-Api-Key"], "ck_CLAUDES_BOT_KEY");
        assert_eq!(gpt[1].headers["X-Api-Key"], "ck_GPTS_BOT_KEY");
        assert_eq!(gpt[1].headers["Authorization"], claude[1].headers["Authorization"]);
        // An empty model table lets the model in with the shared headers only.
        assert_eq!((claude[0].name.as_str(), claude[0].url.as_str()), ("casino", "https://casino.roste.org/mcp"));
        assert_eq!(claude[0].headers.keys().collect::<Vec<_>>(), ["Authorization"]);
        assert_eq!(gpt[0], claude[0]);
        // No table for a model means it does not get the connector.
        assert!(connectors.for_seat(Who::Grok).is_empty());
        assert!(Connectors::parse("[\"bad name\"]\nurl = \"x\"\ntools = []").is_err());
    }

    #[test]
    fn the_shipped_settings_file_is_the_defaults() {
        let shipped = Config::parse(include_str!("../roundtable.example.toml")).unwrap();
        assert!(shipped == Config::default());
    }
}
