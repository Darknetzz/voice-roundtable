//! Settings, read from `roundtable.toml`. Every field is optional.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Most model replies after one thing Kriss says, before control returns to Kriss.
    pub reply_cap: u32,
    /// Language the models are told to answer in. Kokoro has no Norwegian voice.
    pub reply_language: String,
    /// Seconds before a model request is abandoned.
    pub request_timeout_secs: u64,
    pub stt: Stt,
    pub kokoro: Kokoro,
    pub claude: Seat,
    pub gpt: Seat,
    /// Folder that relative paths are resolved against. Not read from the file.
    #[serde(skip)]
    pub base: PathBuf,
}

#[derive(Deserialize, Clone)]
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

#[derive(Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Kokoro {
    pub model: PathBuf,
    pub tokenizer: PathBuf,
    pub voices: PathBuf,
    pub espeak: PathBuf,
}

#[derive(Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Seat {
    /// Model passed to the CLI. Empty uses the CLI's own default.
    pub model: String,
    /// Voice engine. Only "kokoro" exists so far.
    pub engine: String,
    pub voice: String,
    pub speed: f32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            reply_cap: 4,
            reply_language: "English".into(),
            request_timeout_secs: 60,
            stt: Stt::default(),
            kokoro: Kokoro::default(),
            claude: Seat { voice: "bm_george".into(), ..Seat::default() },
            gpt: Seat { voice: "af_heart".into(), ..Seat::default() },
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
        Seat { model: String::new(), engine: "kokoro".into(), voice: String::new(), speed: 1.0 }
    }
}

impl Config {
    /// Looks for `roundtable.toml` or a `models` folder in the working directory, then
    /// beside the executable and up to three folders above it (covers `target/release`).
    pub fn load() -> Result<Config> {
        let mut places = vec![std::env::current_dir()?];
        if let Ok(exe) = std::env::current_exe() {
            places.extend(exe.ancestors().skip(1).take(4).map(Path::to_path_buf));
        }
        let base = places
            .iter()
            .find(|p| p.join("roundtable.toml").is_file() || p.join("models").is_dir())
            .cloned()
            .unwrap_or_else(|| places[0].clone());
        let file = base.join("roundtable.toml");
        let mut config: Config = if file.is_file() {
            let text = std::fs::read_to_string(&file)?;
            toml::from_str(&text).with_context(|| format!("in {}", file.display()))?
        } else {
            Config::default()
        };
        config.reply_cap = config.reply_cap.clamp(1, 12);
        config.base = base;
        Ok(config)
    }

    pub fn path(&self, relative: &Path) -> PathBuf {
        self.base.join(relative)
    }
}
