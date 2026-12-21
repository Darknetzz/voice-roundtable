//! Kokoro, through ONNX Runtime, with espeak-ng for how words sound.

use super::{Audio, BLENDS, Voice};
use crate::backend::quiet;
use crate::config::{Config, Seat};
use anyhow::{Context, Result, anyhow, bail, ensure};
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

const KOKORO_RATE: u32 = 24_000;
const STYLE_WIDTH: usize = 256;
const MAX_TOKENS: usize = 510;

/// A voice's style vectors: its file in `folder`, or else the mix `BLENDS` names it for.
pub fn styles(folder: &Path, voice: &str) -> Result<Vec<f32>> {
    let file = folder.join(format!("{voice}.bin"));
    if !file.exists()
        && let Some((_, parts)) = BLENDS.iter().find(|(name, _)| *name == voice)
    {
        let read = parts.iter().map(|(part, share)| Ok((styles(folder, part)?, *share)));
        return blend(&read.collect::<Result<Vec<_>>>()?).with_context(|| format!("mixing voice {voice}"));
    }
    let bytes = std::fs::read(&file).with_context(|| format!("reading voice {}", file.display()))?;
    ensure!(
        bytes.len() >= STYLE_WIDTH * 4 && bytes.len() % (STYLE_WIDTH * 4) == 0,
        "{} is not a Kokoro voice file",
        file.display()
    );
    Ok(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

/// The voices' style vectors weighed by their shares, which need not add up to one.
fn blend(parts: &[(Vec<f32>, f32)]) -> Result<Vec<f32>> {
    let Some((first, _)) = parts.first() else { bail!("no voices to mix") };
    ensure!(parts.iter().all(|(styles, _)| styles.len() == first.len()), "the voices are of different sizes");
    let total: f32 = parts.iter().map(|(_, share)| share).sum();
    ensure!(total > 0.0, "the shares add up to nothing");
    Ok((0..first.len()).map(|i| parts.iter().map(|(styles, share)| styles[i] * share).sum::<f32>() / total).collect())
}

/// The Kokoro model, shared by every Kokoro voice.
pub struct Kokoro {
    session: Mutex<Session>,
    vocab: HashMap<char, i64>,
    espeak: PathBuf,
}

/// ONNX Runtime's environment, made once and kept while the app runs: ort allows one per
/// process, ever, so one dropped after a failed load could not be made again.
fn environment() -> Result<ort::environment::Environment> {
    static ENV: Mutex<Option<ort::environment::Environment>> = Mutex::new(None);
    let mut env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = env.as_ref() {
        return Ok(env.clone());
    }
    Ok(env.insert(ort::init().with_name("roundtable").build()?).clone())
}

impl Kokoro {
    pub fn load(config: &Config) -> Result<Kokoro> {
        let model = config.path(&config.kokoro.model);
        let tokenizer = config.path(&config.kokoro.tokenizer);
        let env = environment()?;
        let session =
            Session::builder(&env)?.commit_from_file(&model).with_context(|| format!("loading {}", model.display()))?;
        for needed in ["input_ids", "style", "speed"] {
            ensure!(
                session.inputs().iter().any(|i| i.name() == needed),
                "{} is not a Kokoro v1.0 ONNX export (no \"{needed}\" input)",
                model.display()
            );
        }
        let json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&tokenizer).with_context(|| format!("reading {}", tokenizer.display()))?,
        )?;
        let vocab = json["model"]["vocab"]
            .as_object()
            .context("tokenizer.json has no model.vocab")?
            .iter()
            .filter_map(|(k, v)| Some((k.chars().next()?, v.as_i64()?)))
            .collect();
        Ok(Kokoro { session: Mutex::new(session), vocab, espeak: config.kokoro.espeak.clone() })
    }

    /// Text to Kokoro's phoneme alphabet, via espeak-ng. Punctuation is kept: it drives pauses.
    fn phonemes(&self, text: &str, british: bool) -> Result<String> {
        let mut out = String::new();
        let mut clause = String::new();
        let flush = |clause: &mut String, out: &mut String| -> Result<()> {
            if clause.chars().any(char::is_alphanumeric) {
                out.push_str(&from_espeak(&self.espeak(clause, british)?, british));
            }
            clause.clear();
            Ok(())
        };
        for c in text.chars() {
            if matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | '—' | '…') {
                flush(&mut clause, &mut out)?;
                out.push(c);
                out.push(' ');
            } else {
                clause.push(c);
            }
        }
        flush(&mut clause, &mut out)?;
        Ok(out.trim().chars().filter(|c| self.vocab.contains_key(c)).collect())
    }

    fn espeak(&self, text: &str, british: bool) -> Result<String> {
        let mut child = quiet(&self.espeak)
            .args(["-q", "--ipa", "-v", if british { "en-gb" } else { "en-us" }, "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("starting {} (is eSpeak NG installed?)", self.espeak.display()))?;
        // Without the trailing newline espeak-ng drops the last character.
        child.stdin.take().unwrap().write_all(format!("{text}\n").as_bytes())?;
        let output = child.wait_with_output()?;
        ensure!(output.status.success(), "espeak-ng failed");
        Ok(String::from_utf8_lossy(&output.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn synthesise(&self, phonemes: &str, styles: &[f32], speed: f32) -> Result<Audio> {
        let mut ids: Vec<i64> = phonemes.chars().filter_map(|c| self.vocab.get(&c).copied()).collect();
        ids.truncate(MAX_TOKENS);
        ensure!(!ids.is_empty(), "nothing to say");
        // The voice file holds one style vector per input length.
        let row = ids.len().min(styles.len() / STYLE_WIDTH - 1);
        let style = styles[row * STYLE_WIDTH..(row + 1) * STYLE_WIDTH].to_vec();
        ids.insert(0, 0);
        ids.push(0);
        let count = ids.len();

        let mut session = self.session.lock().map_err(|_| anyhow!("Kokoro session poisoned"))?;
        let outputs = session.run(ort::inputs![
            "input_ids" => Tensor::from_array(([1, count], ids))?,
            "style" => Tensor::from_array(([1, STYLE_WIDTH], style))?,
            "speed" => Tensor::from_array(([1], vec![speed]))?,
        ])?;
        let (_, samples) = outputs[0].try_extract_tensor::<f32>()?;
        Ok(Audio { samples: samples.to_vec(), rate: KOKORO_RATE })
    }
}

/// espeak-ng's IPA to the symbols Kokoro was trained on (the mapping its own G2P, misaki, uses).
fn from_espeak(ipa: &str, british: bool) -> String {
    let mut s = ipa.to_string();
    for (from, to) in [
        ("ʲ", ""),
        ("r", "ɹ"),
        ("x", "k"),
        ("ç", "k"),
        ("ɬ", "l"),
        ("ɐ", "ə"),
        ("ᵻ", "ɪ"),
        ("ʔ", "t"),
        ("aɪ", "I"),
        ("aʊ", "W"),
        ("eɪ", "A"),
        ("ɔɪ", "Y"),
        ("oʊ", "O"),
        ("əʊ", "Q"),
        ("dʒ", "ʤ"),
        ("tʃ", "ʧ"),
    ] {
        s = s.replace(from, to);
    }
    if !british {
        for (from, to) in [("ɜːɹ", "ɜɹ"), ("ɜː", "ɜɹ"), ("ɚ", "əɹ"), ("ɪə", "iə"), ("ɾ", "T"), ("ː", "")]
        {
            s = s.replace(from, to);
        }
    }
    s
}

pub struct KokoroVoice {
    model: Arc<Kokoro>,
    styles: Vec<f32>,
    british: bool,
    speed: f32,
}

impl KokoroVoice {
    pub fn new(model: Arc<Kokoro>, config: &Config, seat: &Seat) -> Result<KokoroVoice> {
        let styles = styles(&config.path(&config.kokoro.voices), &seat.voice)?;
        // Kokoro voice names start with the accent: a = American, b = British.
        Ok(KokoroVoice { model, styles, british: seat.voice.starts_with('b'), speed: seat.speed })
    }
}

impl Voice for KokoroVoice {
    fn say(&mut self, sentence: &str) -> Result<Audio> {
        let phonemes = self.model.phonemes(sentence, self.british)?;
        self.model.synthesise(&phonemes, &self.styles, self.speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blends_mix_voices_by_their_shares() {
        let mixed = blend(&[(vec![1.0, 2.0], 3.0), (vec![5.0, 6.0], 1.0)]).unwrap();
        assert_eq!(mixed, vec![2.0, 3.0]);
        assert!(blend(&[(vec![1.0], 1.0), (vec![1.0, 2.0], 1.0)]).is_err());
        assert!(blend(&[]).is_err());

        let folder = std::env::temp_dir().join(format!("roundtable-blend-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (name, parts) = BLENDS[0];
        for (i, (part, _)) in parts.iter().enumerate() {
            let bytes: Vec<u8> = (0..STYLE_WIDTH).flat_map(|_| (i as f32).to_le_bytes()).collect();
            std::fs::write(folder.join(format!("{part}.bin")), bytes).unwrap();
        }
        let mixed = styles(&folder, name).unwrap();
        assert_eq!(mixed.len(), STYLE_WIDTH);
        assert!((mixed[0] - parts[1].1 / (parts[0].1 + parts[1].1)).abs() < 1e-6);
        assert!(styles(&folder, BLENDS[1].0).is_err(), "a blend without its voices is not made");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_voice_model_that_failed_to_load_can_be_tried_again() {
        let config = Config { base: std::env::temp_dir().join("roundtable-no-models"), ..Config::default() };
        for attempt in 0..2 {
            let Err(e) = Kokoro::load(&config) else { panic!("loaded with no model") };
            let why = format!("{e:#}");
            assert!(why.contains("loading"), "attempt {attempt}: {why}");
        }
    }

    #[test]
    fn maps_espeak_ipa_to_kokoro_symbols() {
        assert_eq!(from_espeak("həlˈoʊ ðˈɛɹ", false), "həlˈO ðˈɛɹ");
        assert_eq!(from_espeak("dʒˈʌdʒ tʃˈɜːtʃ", false), "ʤˈʌʤ ʧˈɜɹʧ");
        assert_eq!(from_espeak("ɡˈəʊ fˈɜːst", true), "ɡˈQ fˈɜːst");
    }
}
