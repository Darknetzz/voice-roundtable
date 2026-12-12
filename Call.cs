using System.Diagnostics;
using System.Text;
using System.Text.RegularExpressions;

sealed class Call
{
    readonly List<string> history = [];
    CancellationTokenSource? active;
    string speaker = "Codex", draft = "";
    int confirmed, remaining;
    public event Action<string>? Logged;
    public event Action<string>? State;
    public event Action? Silence;
    public string Context => string.Join("\n", history.TakeLast(40));

    void Record(string name, string text)
    {
        string line = name + ": " + Regex.Replace(text, @"\s+", " ").Trim();
        history.Add(line);
        Logged?.Invoke(line);
    }

    public void Interrupt()
    {
        var old = active;
        active = null;
        old?.Cancel();
        old?.Dispose();
        Silence?.Invoke();
        if (confirmed > 0) Record(speaker, draft[..confirmed].Trim() + " [interrupted]");
        draft = "";
        confirmed = remaining = 0;
        State?.Invoke("Ready");
    }

    public void Clear() { Interrupt(); history.Clear(); }

    public void Begin(string input, int limit)
    {
        Interrupt();
        Record("You", input);
        var name = Regex.Match(input, @"\b(claude|clawed|codex|code x|codecs)\b", RegexOptions.IgnoreCase);
        speaker = name.Value.StartsWith("cl", StringComparison.OrdinalIgnoreCase) ? "Claude" : "Codex";
        remaining = limit;
        active = new();
    }

    public async Task Next(Func<string, string, CancellationToken, Task<string>> ask,
                           Action<string, string> speak)
    {
        if (active == null) return;
        var token = active.Token;
        State?.Invoke(speaker + " is thinking…");
        try
        {
            var answer = (await ask(speaker, Context, token)).Trim();
            if (token.IsCancellationRequested) return;
            if (answer.Length == 0) throw new Exception("Empty response from " + speaker);
            draft = answer.Length > 800 ? answer[..800] : answer;
            State?.Invoke(speaker + " is speaking");
            speak(speaker, draft);
        }
        catch (Exception e) when (!token.IsCancellationRequested)
        {
            Interrupt();
            State?.Invoke(e.Message);
        }
        catch (Exception) when (token.IsCancellationRequested) { }
    }

    // Start of a new word confirms completion of the preceding words.
    public void Progress(int index) => confirmed = Math.Clamp(index, 0, draft.Length);

    public bool Finished()
    {
        if (draft == "") return false;
        Record(speaker, draft);
        draft = "";
        confirmed = 0;
        speaker = speaker == "Codex" ? "Claude" : "Codex";
        if (--remaining > 0) return true;
        Interrupt();
        State?.Invoke("Turn limit reached · Say something to continue");
        return false;
    }
}

static class Cli
{
    public static async Task<string> Ask(string name, string history, CancellationToken stop)
    {
        bool codex = name == "Codex";
        string exe = codex ? "codex.exe" : "claude.exe";
        var path = Environment.GetEnvironmentVariable("PATH")!.Split(';')
            .Select(d => Path.Combine(d.Trim('"'), exe)).FirstOrDefault(File.Exists);
        if (path == null && codex)
        {
            using var query = Process.Start(new ProcessStartInfo("powershell.exe")
            {
                Arguments = "-NoProfile -NonInteractive -Command \"(Get-AppxPackage OpenAI.Codex).InstallLocation\"",
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true
            })!;
            var location = (await query.StandardOutput.ReadToEndAsync(stop)).Trim();
            if (location.Length > 0) path = Path.Combine(location, "app", "resources", exe);
        }
        path ??= Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".local", "bin", exe);
        if (!File.Exists(path)) throw new Exception("Add " + exe + " to PATH and restart.");
        string rule = $"You are {name} in a live call with a human and {(codex ? "Claude" : "Codex")}. " +
            "Reply only as yourself to the last speaker. Engage with the other assistant's point. " +
            "Use one or two short spoken sentences, no labels or formatting. Conversation only. Never use tools or take actions.";
        string[] args = codex ?
            ["exec","--ephemeral","--skip-git-repo-check","--ignore-user-config","--ignore-rules",
             "--sandbox","read-only","--disable","shell_tool","--disable","unified_exec",
             "--disable","apps","--disable","plugins","--disable","hooks","--disable","multi_agent",
             "-c","web_search=\"disabled\"","-c","project_doc_max_bytes=0","-"] :
            ["-p","--tools","","--strict-mcp-config","--disable-slash-commands","--setting-sources","",
             "--settings","{\"disableAllHooks\":true}","--no-session-persistence","--system-prompt",rule];
        var dir = Directory.CreateTempSubdirectory("Roundtable-");
        try
        {
            var info = new ProcessStartInfo(path)
            {
                WorkingDirectory = dir.FullName,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardInputEncoding = new UTF8Encoding(false),
                StandardOutputEncoding = Encoding.UTF8
            };
            foreach (var a in args) info.ArgumentList.Add(a);
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(stop);
            timeout.CancelAfter(TimeSpan.FromSeconds(120));
            using var p = Process.Start(info)!;
            using var registration = timeout.Token.Register(() =>
            {
                try { p.Kill(true); } catch (InvalidOperationException) { } catch (System.ComponentModel.Win32Exception) { }
            });
            var output = p.StandardOutput.ReadToEndAsync();
            var error = p.StandardError.ReadToEndAsync();
            await p.StandardInput.WriteLineAsync((codex ? rule + "\n" : "") + "Call transcript:\n" + history);
            p.StandardInput.Close();
            await p.WaitForExitAsync();
            var result = await output;
            var detail = (await error).Trim();
            if (timeout.IsCancellationRequested) throw new TimeoutException(name + " timed out.");
            if (p.ExitCode != 0)
            {
                if (detail == "") detail = result;
                throw new Exception(name + ": " + detail[Math.Max(0, detail.Length - 300)..]);
            }
            return result;
        }
        finally { try { dir.Delete(); } catch (IOException) { } }
    }
}

