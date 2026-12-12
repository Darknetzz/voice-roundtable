//! Settings, read from `roundtable.toml`. Every field is optional.

use crate::turns::Who;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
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
}

impl Default for Config {
    fn default() -> Self {
        Config {
            reply_cap: 4,
            reply_language: "English".into(),
            request_timeout_secs: 60,
            stt: Stt::default(),
            kokoro: Kokoro::default(),
            claude: Seat { voice: "bf_emma".into(), ..Seat::default() },
            gpt: Seat { voice: "af_heart".into(), ..Seat::default() },
            grok: Seat { voice: "af_bella".into(), ..Seat::default() },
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
        Seat { enabled: true, model: String::new(), engine: "kokoro".into(), voice: String::new(), speed: 1.0 }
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
            toml::from_str(&text).with_context(|| format!("in {}", file.display()))?
        } else {
            Config::default()
        };
        config.reply_cap = config.reply_cap.clamp(1, 12);
        config.base = base;
        Ok(config)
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

    /// The models taking part, in seating order.
    pub fn enabled(&self) -> Vec<Who> {
        Who::ALL.into_iter().filter(|who| self.seat(*who).enabled).collect()
    }

    pub fn path(&self, relative: &Path) -> PathBuf {
        self.base.join(relative)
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
        config.stt.languages = vec!["no".into()];
        let loaded: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert!(loaded == config);
        assert_eq!(loaded.enabled(), [Who::Claude, Who::Gpt]);
    }

    #[test]
    fn the_shipped_settings_file_is_the_defaults() {
        let shipped: Config = toml::from_str(include_str!("../roundtable.toml")).unwrap();
        assert!(shipped == Config::default());
    }
}
