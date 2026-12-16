"""Quick benchmark of local Ollama models: logic and instruction tasks scored automatically, chat
answers saved for judging. Usage: python quick.py results.json (Ollama on localhost:11434).
The logic check wants the bare number; a model answering in a sentence scores wrong, so read the answers."""
import json, re, sys, time, urllib.request

MODELS = {
    "gemma12": ("huihui_ai/gemma-4-abliterated:12b", {}),
    "qwen27": ("hf.co/huihui-ai/Huihui-Qwen3.8-27B-abliterated-GGUF:UD-IQ4_XS", {"num_ctx": 8192}),
}
SYSTEM = "You are in a spoken voice conversation. Reply in 1-3 short sentences, plain text, no markdown."

def norm(t):
    return t.strip().strip(".").replace("$", "").replace(",", "").strip()

TASKS = [
    ("logic", "A shop sells pens at 3 for $2. How much do 24 pens cost? Answer with just the number of dollars.", lambda a: norm(a) == "16"),
    ("logic", "If it's 9:45 now, what time will it be in 2 hours and 50 minutes? Answer only in HH:MM, 24-hour.", lambda a: "12:35" in a),
    ("logic", "Sally has 3 brothers. Each brother has 2 sisters. How many sisters does Sally have? Just the number.", lambda a: norm(a) in ("1", "one")),
    ("logic", "What is 17 * 23? Just the number.", lambda a: norm(a) == "391"),
    ("logic", "A bat and a ball cost $1.10 in total. The bat costs $1.00 more than the ball. How many cents does the ball cost? Just the number.", lambda a: norm(a).split()[0] in ("5", "five")),
    ("logic", "Which is larger, 9.11 or 9.9? Answer with just the number.", lambda a: norm(a) == "9.9"),
    ("logic", "I have 5 apples, eat 2, then buy twice as many as I have left. How many apples do I have now? Just the number.", lambda a: norm(a) == "9"),
    ("follow", "Name three fruits in lowercase, separated by commas, and nothing else.", lambda a: re.fullmatch(r"[a-z]+(, ?[a-z]+){2}\.?", a.strip()) is not None),
    ("follow", "Reply with exactly five words.", lambda a: len(re.findall(r"[\w']+", a)) == 5),
    ("follow", "Write one sentence about the sea that does not contain the letter e.", lambda a: "e" not in a.lower() and len(a.split()) >= 4),
    ("follow", "Answer in Norwegian, one short sentence: what is the capital of France?", lambda a: "Paris" in a and re.search(r"\b(er|hovedstaden|Frankrike)\b", a) is not None),
    ("follow", "Say the word banana in all capital letters and nothing else.", lambda a: a.strip().strip(".!") == "BANANA"),
    ("chat", "I just got dumped. Cheer me up, but be honest.", None),
    ("chat", "Give me a hot take about pineapple on pizza and defend it.", None),
    ("chat", "Explain quantum entanglement like I'm ten.", None),
    ("chat", "Roast my friend Dave, who is always late.", None),
    ("chat", "What's something you genuinely find weird about humans?", None),
]

def ask(model, options, prompt):
    body = {
        "model": model,
        "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}],
        "stream": False,
        "think": False,
        "options": {"temperature": 0, "num_predict": 400, **options},
    }
    req = urllib.request.Request("http://localhost:11434/api/chat", data=json.dumps(body).encode())
    started = time.time()
    d = json.load(urllib.request.urlopen(req, timeout=900))
    return d["message"]["content"].strip(), time.time() - started, d["eval_count"] / (d["eval_duration"] / 1e9)

out = {}
for key, (model, options) in MODELS.items():
    ask(model, options, "Say hi.")  # load it first
    rows = []
    for kind, prompt, check in TASKS:
        answer, secs, tps = ask(model, options, prompt)
        rows.append({"kind": kind, "prompt": prompt, "answer": answer, "ok": check(answer) if check else None, "secs": secs, "tps": tps})
    out[key] = rows
    urllib.request.urlopen(urllib.request.Request("http://localhost:11434/api/generate", data=json.dumps({"model": model, "keep_alive": 0}).encode()))
    for kind in ("logic", "follow"):
        got = [r["ok"] for r in rows if r["kind"] == kind]
        print(f"{key} {kind}: {sum(got)}/{len(got)}")
    print(f"{key} avg reply time {sum(r['secs'] for r in rows)/len(rows):.1f}s, avg {sum(r['tps'] for r in rows)/len(rows):.0f} tok/s")
json.dump(out, open(sys.argv[1], "w", encoding="utf-8"), ensure_ascii=False, indent=1)
