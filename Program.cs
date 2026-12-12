using System.Speech.Recognition;
using System.Speech.Synthesis;

sealed class Room : Form
{
    readonly Call call = new();
    readonly SpeechSynthesizer voice = new();
    SpeechRecognitionEngine? mic;
    Prompt? playing;
    readonly Label status = new() { Dock = DockStyle.Top, Height = 64, Padding = new(8), Text = "Use headphones to prevent feedback. Start the mic or type below." };
    readonly RichTextBox log = new()
    {
        Dock = DockStyle.Fill,
        ReadOnly = true,
        BorderStyle = BorderStyle.None,
        BackColor = Color.FromArgb(26, 33, 46),
        Font = new("Segoe UI", 12),
        DetectUrls = false
    };
    readonly TextBox entry = new() { Dock = DockStyle.Fill, PlaceholderText = "Claude, what do you think?   ·   Enter to send" };
    readonly NumericUpDown limit = new() { Minimum = 1, Maximum = 30, Value = 6, Width = 65 };
    readonly Button listen = new() { Text = "Start mic", AutoSize = true };
    readonly string[] names;

    public Room()
    {
        Text = "Voice Roundtable";
        Font = new("Segoe UI", 11);
        Size = new(850, 610);
        MinimumSize = new(720, 420);
        Padding = new(18);
        BackColor = Color.FromArgb(240, 244, 250);
        var bar = new FlowLayoutPanel { Dock = DockStyle.Top, Height = 48 };
        var stop = new Button { Text = "Stop", AutoSize = true };
        var clear = new Button { Text = "Clear", AutoSize = true };
        bar.Controls.AddRange([listen, stop, clear, new Label { Text = "Assistant turns", AutoSize = true, Padding = new(18, 5, 0, 0) }, limit]);
        var bottom = new Panel { Dock = DockStyle.Bottom, Height = 52, Padding = new(0, 12, 0, 0) };
        var send = new Button { Dock = DockStyle.Right, Text = "Send", Width = 90 };
        bottom.Controls.Add(entry);
        bottom.Controls.Add(send);
        Controls.AddRange([log, bottom, status, bar]);
        names = voice.GetInstalledVoices().Where(v => v.Enabled).Select(v => v.VoiceInfo.Name!).ToArray();
        call.State += s => status.Text = s;
        call.Logged += line =>
        {
            log.SelectionStart = log.TextLength;
            log.SelectionColor = line.StartsWith("You:") ? Color.White : line.StartsWith("Claude:") ? Color.PeachPuff : Color.Aquamarine;
            log.AppendText("  " + line + "\n\n");
            log.ScrollToCaret();
        };
        call.Silence += () => { if (playing != null) { playing = null; voice.SpeakAsyncCancelAll(); } };
        voice.SpeakProgress += (_, e) => { if (playing == e.Prompt) call.Progress(e.CharacterPosition); };
        voice.SpeakCompleted += (_, e) =>
        {
            if (playing != e.Prompt) return;
            playing = null;
            if (e.Cancelled || e.Error != null) { call.Interrupt(); status.Text = e.Error?.Message ?? "Stopped"; }
            else if (call.Finished()) Reply();
        };
        listen.Click += (_, _) => { if (mic == null) StartMic(); else StopCall(); };
        stop.Click += (_, _) => StopCall();
        clear.Click += (_, _) => { StopCall(); call.Clear(); log.Clear(); };
        send.Click += (_, _) => { var input = entry.Text.Trim(); entry.Clear(); Submit(input); };
        AcceptButton = send;
        FormClosing += (_, _) => { StopCall(); voice.Dispose(); };
    }

    void StopCall()
    {
        call.Interrupt();
        var old = mic;
        mic = null;
        listen.Text = "Start mic";
        old?.RecognizeAsyncCancel();
        old?.Dispose();
        status.Text = "Stopped · Mic off";
    }

    void StartMic()
    {
        try
        {
            mic = new SpeechRecognitionEngine(new System.Globalization.CultureInfo("en-US"));
            mic.LoadGrammar(new DictationGrammar());
            mic.SetInputToDefaultAudioDevice();
            mic.SpeechDetected += (s, _) => { if (s == mic) { call.Interrupt(); status.Text = "Listening…"; } };
            mic.SpeechRecognized += (s, e) => { if (s == mic) Submit(e.Result.Text); };
            mic.SpeechRecognitionRejected += (s, _) => { if (s == mic) status.Text = "Didn't catch that · Try again"; };
            mic.RecognizeCompleted += (s, e) => { if (s == mic) { StopCall(); status.Text = e.Error?.Message ?? "Mic stopped"; } };
            mic.RecognizeAsync(RecognizeMode.Multiple);
            listen.Text = "Mic on · Stop";
            status.Text = "Listening · Say Codex or Claude to choose who answers first";
        }
        catch (Exception e) { StopCall(); status.Text = e.Message; }
    }

    void Submit(string input)
    {
        if (string.IsNullOrWhiteSpace(input)) return;
        if (input.Trim(' ', '.', '!').Equals("stop", StringComparison.OrdinalIgnoreCase)) { StopCall(); return; }
        call.Begin(input, (int)limit.Value);
        Reply();
    }

    async void Reply() => await call.Next(Cli.Ask, (name, text) =>
    {
        if (names.Length < 2) throw new Exception("Install two Windows desktop speech voices.");
        voice.SelectVoice(names[name == "Codex" ? 0 : 1]);
        playing = voice.SpeakAsync(text);
    });

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Contains("--test") || args.Contains("--live")) return Checks.Run(args.Contains("--live")).GetAwaiter().GetResult();
        ApplicationConfiguration.Initialize();
        Application.Run(new Room());
        return 0;
    }
}

