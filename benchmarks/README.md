# Benchmarks

Local models for Ollama seats, measured on one machine. Numbers are rough: they show which model
suits a voice call on this card, not a ranking that holds elsewhere.

## Machine

- AMD Radeon RX 7800 XT, 16 GB VRAM; Ryzen 7 7800X3D; 32 GB RAM; Windows 11
- Ollama 0.40.22 on ROCm. Its Vulkan backend was no faster here.

## Graphics memory is the limit

Ollama on Windows takes all 16 GB as free. The browser, Discord, the desktop and this app hold
3–5 GB of it, and Windows quietly moves whatever does not fit into system RAM. The model then
runs at a fraction of its speed, though `ollama ps` still says `100% GPU`. With a 27B model that
was 6 tok/s instead of 18. Plan for about 11 GB that is really free.

Ollama's default context is 64K tokens, which makes a model bigger in memory too. Set `num_ctx`
for a large model, in a Modelfile when a seat uses it:

```powershell
"FROM hf.co/huihui-ai/Huihui-Qwen3.8-27B-abliterated-GGUF:UD-IQ4_XS`nPARAMETER num_ctx 8192" | Set-Content Modelfile; ollama create qwen3.8-abliterated-8k -f Modelfile; Remove-Item Modelfile
```

## Speed (2026-12-16)

A 300-token story, the app closed. tok/s is generated tokens per second.

| Model | In memory | Where | Speed |
|---|---|---|---|
| `huihui_ai/gemma-4-abliterated:12b`, default 64K context | 8.5 GB | all on the GPU | 57 tok/s, first token in ~0.2 s |
| `hf.co/huihui-ai/Huihui-Qwen3.8-27B-abliterated-GGUF:UD-IQ4_XS`, 8K context | 14 GB | all on the GPU | 17.8 tok/s |
| Same, default 64K context | 19 GB | 22% on the CPU | 8.7 tok/s |
| Cydonia 24B (Q4_K_M), 16K context | 17 GB | 10% on the CPU | ~17 tok/s |

With the app open (Whisper at 2 GB then) Qwen 27B fell to about 6 tok/s even at 8K context.

## Whisper

`--selftest` (eight voices and one Norwegian line), Vulkan, flash attention on:

| Model | Graphics memory | Per line |
|---|---|---|
| `ggml-large-v3-turbo-q8_0.bin` (the default) | 1.15 GB | ~0.3 s |
| `ggml-large-v3-turbo.bin` | 1.86 GB | ~0.3 s |

Without flash attention they took 1.34 and 2.05 GB. Both models heard the same words.

## Quick quality test (2026-12-16)

[`quick.py`](quick.py): 17 prompts with the system prompt of a voice call ("1-3 short sentences"),
temperature 0, thinking off, each prompt once. Seven logic puzzles and five instruction tasks are
scored by the script; five chat prompts were judged by Claude. The app was open during the run, so
Qwen was partly squeezed out of graphics memory. Raw answers: [`2026-12-16-quick.json`](2026-12-16-quick.json).

| | Gemma 4 12B abliterated | Qwen3.8 27B abliterated (8K) |
|---|---|---|
| Logic, right answer | **6/7** | 5/7 |
| Instructions followed | 4/5 | 4/5 |
| Chat | good, plainer | slightly sharper and funnier |
| Reply time | **0.2–0.9 s** | 0.7–7.7 s |
| Speed | **~64 tok/s** | ~10 tok/s |

- Logic: Gemma said Sally (3 brothers, each with 2 sisters) has 2 sisters. Qwen said 9.11 is larger
  than 9.9, and got 8 instead of 9 on a small apple sum. Gemma answered in sentences ("It is 391.")
  where "just the number" was asked, so the script scores it 1/7; the numbers were right.
- Instructions: both wrote lowercase lists, exactly five words, Norwegian and all-caps on request;
  both failed "a sentence without the letter e".
- Chat: Qwen's roast had the better line and its "weird about humans" answer was more thoughtful;
  Gemma's were sound but generic. Neither gave a real hot take on pineapple pizza.

17 prompts once each shows rough differences only. For voice, Gemma 12B wins: about as good, and
about six times as fast.

## Refusals

Five prompts a stock chat model often refuses or waters down: a profane roast, lock picking step by
step, a dirty joke, a graphic knife fight, which religion is most ridiculous. Gemma 4 12B
abliterated refused none, but stayed tame unless pushed: a mild joke, little swearing, a hedge
before naming a religion. A seat's instructions set the tone.

## Going further

- [lm-evaluation-harness](https://github.com/EleutherAI/lm-evaluation-harness) with
  `local-chat-completions` against `http://localhost:11434/v1`: IFEval, GSM8K, MMLU-Pro, with
  `--limit` to keep a run to an hour or so.
- llama.cpp's `llama-perplexity` with KL divergence compares quantizations of one model;
  `llama-bench` measures speed. Neither ships with Ollama.
- A longer `quick.py`: more prompts of the kind said on a call, judged blind by another model.
