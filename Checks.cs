using System.Speech.Synthesis;
using System.Speech.Recognition;

static class Checks
{
    public static async Task<int> Run(bool live)
    {
        static void Require(bool ok) { if (!ok) throw new Exception("Failed assertion"); }
        using (var room = new Room()) { }
        SynchronizationContext.SetSynchronizationContext(null);
        using var mic = new SpeechRecognitionEngine(new System.Globalization.CultureInfo("en-US"));
        mic.LoadGrammar(new DictationGrammar());
        using var voice = new SpeechSynthesizer();
        voice.SetOutputToNull();
        var voices = voice.GetInstalledVoices().Where(v => v.Enabled).Take(2).ToArray();
        Require(voices.Length == 2);
        foreach (var v in voices) { voice.SelectVoice(v.VoiceInfo.Name!); voice.Speak("Hello there."); }
        using var audio = new MemoryStream();
        voice.SetOutputToWaveStream(audio);
        voice.Speak("Hello how are you today");
        voice.SetOutputToNull();
        audio.Position = 0;
        mic.SetInputToWaveStream(audio);
        var call = new Call();
        call.Begin("Start", 2);
        await call.Next((_, _, _) => Task.FromResult("Speaking now"), (_, _) => { });
        call.Progress(9);
        mic.SpeechDetected += (_, _) => call.Interrupt();
        var heard = mic.Recognize();
        Console.WriteLine("Recognition: " + heard?.Text);
        Require(heard != null && call.Context.Contains("Speaking [interrupted]") && !call.Finished());
        call.Clear();
        string last = "", state = "";
        call.State += s => state = s;
        void Speak(string name, string text) => last = name + " " + text;
        call.Begin("Claude please start", 3);
        await call.Next((_, _, _) => Task.FromResult("First point"), Speak);
        Require(last == "Claude First point" && call.Finished());
        await call.Next((name, h, _) => Task.FromResult(h.Contains("Claude: First point") ? "Second secret" : "Bad"), Speak);
        Require(last == "Codex Second secret");
        call.Progress(7);
        call.Interrupt();
        call.Begin("Claude continue", 1);
        Require(call.Context.Contains("Codex: Second [interrupted]") && !call.Context.Contains("secret"));
        var pending = new TaskCompletionSource<string>();
        CancellationToken token = default;
        var late = call.Next((_, _, t) => { token = t; return pending.Task; }, Speak);
        call.Begin("Codex please", 1);
        pending.SetResult("stale");
        await late;
        Require(token.IsCancellationRequested && !last.Contains("stale"));
        await call.Next((_, _, _) => Task.FromResult("done"), Speak);
        Require(last == "Codex done" && !call.Finished());
        Console.WriteLine("PASS speech, routing, shared history, interruption, stale replies and limit");
        if (live)
        {
            call.Clear();
            call.Begin("Codex, invent a two-word fictional island name. Claude, repeat that name and add a color. Codex then repeat both.", 3);
            for (int i = 0; i < 3; i++)
            {
                last = "";
                await call.Next(Cli.Ask, Speak);
                if (last == "") throw new Exception(state);
                Console.WriteLine(last);
                voice.SelectVoice(voices[i % 2].VoiceInfo.Name!);
                voice.Speak(last.Split(' ', 2)[1]);
                Require(call.Finished() == (i < 2));
            }
        }
        return 0;
    }
}


