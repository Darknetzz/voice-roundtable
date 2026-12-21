//! Whisper, through whisper.cpp.

use super::Transcriber;
use crate::audio::MIC_RATE;
use crate::config::Stt;
use anyhow::{Context, Result};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

/// Mean word probability below which a segment is treated as a guess at noise.
const MIN_CONFIDENCE: f32 = 0.5;

pub struct Whisper {
    state: WhisperState,
    threads: i32,
    /// The names Whisper is told to expect: yours and the agents'.
    hint: String,
    _context: WhisperContext,
}

impl Whisper {
    pub fn load(model: &std::path::Path, stt: &Stt, hint: String) -> Result<Whisper> {
        whisper_rs::install_logging_hooks();
        // Flash attention keeps Whisper's buffers small: the GPU is shared with local models.
        let mut params = WhisperContextParameters::default();
        params.flash_attn(true);
        let context =
            WhisperContext::new_with_params(model, params).with_context(|| format!("loading {}", model.display()))?;
        let state = context.create_state()?;
        Ok(Whisper { state, threads: stt.threads, hint, _context: context })
    }

    fn run(&mut self, samples: &[f32], language: &str) -> Result<(String, String)> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_language(Some(language));
        params.set_no_context(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // Names Whisper would otherwise spell by ear ("Cloud"). On pure noise it sometimes
        // repeats this back, which `clean` drops.
        params.set_initial_prompt(&self.hint);
        self.state.full(params, samples)?;

        let mut text = String::new();
        for segment in self.state.as_iter() {
            // Noise makes Whisper guess: it says so itself through low word probabilities.
            let words = (0..segment.n_tokens()).filter_map(|i| segment.get_token(i));
            let (mut sum, mut count) = (0.0, 0);
            for word in words.filter(|w| w.to_str_lossy().is_ok_and(|t| !t.starts_with("[_"))) {
                sum += word.token_probability();
                count += 1;
            }
            let confidence = if count == 0 { 0.0 } else { sum / count as f32 };
            if segment.no_speech_probability() < 0.6 && confidence >= MIN_CONFIDENCE {
                text.push_str(&segment.to_str_lossy()?);
            }
        }
        let spoken = whisper_rs::get_lang_str(self.state.full_lang_id_from_state()).unwrap_or("").to_string();
        Ok((text, spoken))
    }
}

impl Transcriber for Whisper {
    fn transcribe(&mut self, samples: &[f32], allowed: &[String]) -> Result<String> {
        // Whisper rejects clips under a second; pad with silence.
        let mut padded = samples.to_vec();
        padded.resize(padded.len().max(MIC_RATE as usize * 11 / 10), 0.0);

        let text = match allowed {
            [] => self.run(&padded, "auto")?.0,
            [only] => self.run(&padded, only)?.0,
            _ => {
                let (text, spoken) = self.run(&padded, "auto")?;
                // Short clips are sometimes detected as a language you do not speak.
                if allowed.contains(&spoken) { text } else { self.run(&padded, &allowed[0])?.0 }
            }
        };
        Ok(clean(&text))
    }
}

/// Lines Whisper is known to invent from silence or noise, in English and Norwegian.
const INVENTED: [&str; 10] = [
    "thank you",
    "thanks for watching",
    "thank you for watching",
    "you",
    "bye",
    "takk for at du så på",
    "takk for at dere så på",
    "teksting av nicolai winther",
    "undertekster av ai-media",
    "takk",
];

fn clean(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let bare: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').collect();
    // "[BLANK_AUDIO]", "(music)" and the like.
    let noise = text.starts_with(['[', '(']) && text.ends_with([']', ')']);
    // "Meee! Meee! Meee!": the same word three times running is Whisper stuck on a noise.
    let words: Vec<&str> = bare.split_whitespace().collect();
    let stuck = words.windows(3).any(|w| w[0] == w[1] && w[1] == w[2]);
    // The name hint given to Whisper, echoed back with nothing else.
    let echo = words.len() <= 4 && words.contains(&"claude") && words.contains(&"gpt");
    if noise || stuck || echo || words.is_empty() || INVENTED.contains(&bare.trim()) {
        return String::new();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invented_lines_are_dropped() {
        let stuck = "Pffft! Meeeeee! Meeeeee! Meeeeee! Meeeeee!";
        for text in [
            "",
            " Thank you. ",
            "[BLANK_AUDIO]",
            "(music)",
            "Teksting av Nicolai Winther",
            "...",
            "Takk.",
            stuck,
            "Adda, Claude, GPT.",
            "Ada, Claude, GPT, Grok.",
        ] {
            assert_eq!(clean(text), "", "{text:?}");
        }
        assert_eq!(clean("  Thank you,  Claude. "), "Thank you, Claude.");
    }
}
