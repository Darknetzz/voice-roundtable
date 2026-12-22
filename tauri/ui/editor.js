// The editor: files of the conversation's projects in tabs, drawn by CodeMirror
// (`vendor/codemirror.js`, the global `CM`). A file's text reaches the page only through it,
// never as HTML. Files are read and saved through the app's own commands (`ws_read`,
// `ws_write`), named by project index and a path inside the project.

(() => {
  const work = window.work;

  // Each open file: where it is, its editor state, the text as it is on disk (`saved`) and
  // what the file was like then (`stamp`). A tab with a `key` is no file but text a plugin
  // shows (`work.openText`), such as a diff: read-only, never saved or followed on disk.
  const tabs = [];
  let at = -1;
  let problem = "";
  // How many files with unsaved changes the app was last told of.
  let told = 0;

  const pane = make("div");
  pane.id = "editor";
  const bar = make("div");
  bar.id = "tabs";
  bar.className = "tabbar";
  const code = make("div");
  code.id = "code";
  // The file as it reads (`work.previews`), beside its text or in its place. In the page itself,
  // so `style.css` applies; what goes in it is the plugin's to make safe.
  const preview = make("div");
  preview.id = "file-preview";
  preview.tabIndex = 0;
  const sheet = make("div", "", code, preview);
  sheet.id = "sheet";
  // Under the file: where the cursor is, and what the file is (indent, line ends, language).
  const status = make("div");
  status.id = "filebar";
  pane.append(bar, sheet, status);
  $("work-main").append(pane);

  // The app's own colours, so the editor looks like the rest of the window.
  const theme = CM.EditorView.theme(
    {
      "&": { height: "100%", backgroundColor: "var(--back)", color: "var(--text)", fontSize: "var(--code-size)" },
      "&.cm-focused": { outline: "none" },
      ".cm-scroller": { fontFamily: "var(--code-font)", lineHeight: "var(--leading)" },
      // The window lets only messages be selected: a file's text can be too.
      ".cm-content": { caretColor: "var(--text)", userSelect: "text" },
      ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--text)" },
      "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground": {
        backgroundColor: "var(--select)",
      },
      ".cm-gutters": { backgroundColor: "var(--back)", color: "var(--weak)", border: "none" },
      // Diffs (`diffMarks`): lines added and removed, the words that changed in them, a hunk's
      // header, and the room left on one side of a side-by-side diff.
      ".cm-diff-add": { backgroundColor: "var(--diff-add)" },
      ".cm-diff-del": { backgroundColor: "var(--diff-del)" },
      ".cm-diff-add-word": { backgroundColor: "var(--diff-add-word)", borderRadius: "2px" },
      ".cm-diff-del-word": { backgroundColor: "var(--diff-del-word)", borderRadius: "2px" },
      ".cm-diff-hunk": { backgroundColor: "color-mix(in srgb, var(--accent) 10%, transparent)", color: "var(--weak)" },
      ".cm-diff-head": { color: "var(--weak)" },
      ".cm-diff-filler": {
        backgroundImage: "repeating-linear-gradient(-45deg, transparent 0 4px, color-mix(in srgb, var(--text) 7%, transparent) 4px 5px)",
      },
      ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--text) 4%, transparent)" },
      ".cm-activeLineGutter": { backgroundColor: "color-mix(in srgb, var(--text) 6%, transparent)", color: "var(--text)" },
      ".cm-panels": { backgroundColor: "var(--panel)", color: "var(--text)" },
      ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--edge)" },
      ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--edge)" },
      ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--warn) 25%, transparent)", outline: "1px solid color-mix(in srgb, var(--warn) 45%, transparent)" },
      ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "color-mix(in srgb, var(--accent) 40%, transparent)" },
      ".cm-selectionMatch": { backgroundColor: "color-mix(in srgb, var(--text) 10%, transparent)" },
      "&.cm-focused .cm-matchingBracket, &.cm-focused .cm-nonmatchingBracket": {
        backgroundColor: "color-mix(in srgb, var(--text) 14%, transparent)",
        outline: "none",
      },
      ".cm-foldPlaceholder": { backgroundColor: "var(--button)", border: "none", color: "var(--weak)" },
      ".cm-tooltip": { backgroundColor: "var(--panel)", border: "1px solid var(--edge)", color: "var(--text)" },
      ".cm-tooltip-autocomplete ul li[aria-selected]": { backgroundColor: "var(--select)", color: "var(--text)" },
      // Problems from Diagnostics (`work.lints`): wavy lines under the text, a bar by each message.
      ".cm-diagnostic": { whiteSpace: "pre-wrap", fontFamily: "var(--code-font)" },
      ".cm-diagnostic-error": { borderLeftColor: "var(--bad)" },
      ".cm-diagnostic-warning": { borderLeftColor: "var(--warn)" },
      ".cm-diagnostic-info": { borderLeftColor: "var(--weak)" },
      ".cm-diagnosticSource": { color: "var(--weak)", opacity: "1" },
      // CodeMirror draws the waves as pictures, in colours of its own: lines in the theme's.
      ".cm-lintRange": { backgroundImage: "none", textDecoration: "underline wavy", textUnderlineOffset: "3px" },
      ".cm-lintRange-error": { textDecorationColor: "var(--bad)" },
      ".cm-lintRange-warning": { textDecorationColor: "var(--warn)" },
      ".cm-lintRange-info, .cm-lintRange-hint": { textDecorationColor: "var(--weak)" },
      // Its gutter marks are pictures too, which the content security policy refuses: dots.
      ".cm-lint-marker": { content: "normal", width: "0.55em", height: "0.55em", margin: "0.3em auto 0", borderRadius: "50%" },
      ".cm-lint-marker-error": { backgroundColor: "var(--bad)" },
      ".cm-lint-marker-warning": { backgroundColor: "var(--warn)" },
      ".cm-lint-marker-info": { backgroundColor: "var(--weak)" },
      ".cm-textfield": {
        backgroundColor: "var(--back)",
        color: "var(--text)",
        border: "1px solid var(--edge)",
        borderRadius: "4px",
      },
      ".cm-button": {
        backgroundImage: "none",
        backgroundColor: "var(--button)",
        color: "var(--text)",
        border: "0",
        borderRadius: "4px",
      },
      ".cm-panel.cm-search": { padding: "6px 8px" },
      ".cm-panel.cm-search label": { color: "var(--weak)", fontSize: "13px" },
      ".cm-panel.cm-search button": { margin: "2px 3px", padding: "2px 9px", font: "inherit", fontSize: "13px" },
      ".cm-panel.cm-search [name=close]": { backgroundColor: "transparent", color: "var(--weak)", fontSize: "18px" },
      ".cm-panel input[type=checkbox]": { verticalAlign: "middle" },
      ".cm-panel.cm-gotoLine": { padding: "6px 8px" },
    },
    { dark: true },
  );
  const t = CM.tags;
  const colours = CM.HighlightStyle.define([
    { tag: [t.keyword, t.modifier, t.operatorKeyword, t.controlKeyword, t.definitionKeyword], color: "var(--syn-keyword)" },
    { tag: [t.string, t.special(t.string), t.regexp, t.inserted], color: "var(--syn-string)" },
    { tag: [t.number, t.bool, t.atom, t.null, t.unit], color: "var(--syn-number)" },
    { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: "var(--syn-comment)", fontStyle: "italic" },
    { tag: [t.typeName, t.className, t.namespace, t.tagName], color: "var(--syn-type)" },
    { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName, t.labelName], color: "var(--syn-function)" },
    { tag: [t.propertyName, t.attributeName], color: "var(--syn-property)" },
    { tag: [t.operator, t.punctuation, t.separator, t.bracket], color: "var(--syn-punct)" },
    { tag: [t.meta, t.annotation, t.processingInstruction], color: "var(--syn-meta)" },
    { tag: [t.heading], color: "var(--syn-function)", fontWeight: "bold" },
    { tag: [t.link, t.url], color: "var(--syn-property)", textDecoration: "underline" },
    { tag: [t.emphasis], fontStyle: "italic" },
    { tag: [t.strong], fontWeight: "bold" },
    { tag: [t.deleted, t.invalid], color: "var(--syn-invalid)" },
  ]);
  // What the Editor settings say (`view.editor`), set again in every tab when they change.
  const prefs = new CM.Compartment();
  const unnumbered = CM.EditorView.theme({ ".cm-gutter.cm-lineNumbers": { display: "none !important" } });

  /// How a file is indented: `{ tabs, size }`, or null if it does not say. Read from its first
  /// lines: tabs if most indented lines start with one, else the step lines most often go in by.
  function indentOf(text) {
    let [tabbed, spaced, last] = [0, 0, 0];
    const steps = new Map();
    for (const line of text.split("\n", 2000)) {
      const [lead] = /^[ \t]*/.exec(line);
      const rest = line.slice(lead.length).trimEnd();
      // Blank lines say nothing, nor do a block comment's, which are one space further in.
      if (!rest || rest.startsWith("*")) continue;
      if (lead.startsWith("\t")) tabbed++;
      else if (lead) spaced++;
      const step = lead.includes("\t") ? 0 : lead.length - last;
      if (step >= 2 && step <= 8) steps.set(step, (steps.get(step) ?? 0) + 1);
      last = lead.includes("\t") ? 0 : lead.length;
    }
    if (tabbed > spaced) return { tabs: true, size: null };
    const [size] = [...steps].sort((a, b) => b[1] - a[1] || a[0] - b[0])[0] ?? [];
    return size ? { tabs: false, size } : null;
  }

  /// The indent a tab is typed with: its file's own (`tab.indent`), else the settings'.
  function indentFor(own) {
    const { tabs, indent, detect_indent } = view.editor;
    const found = detect_indent ? own : null;
    return { tabs: found?.tabs ?? tabs, size: found?.size ?? indent };
  }

  function preferred(own) {
    const { wrap, line_numbers, indent } = view.editor;
    const { tabs, size } = indentFor(own);
    return [
      CM.EditorState.tabSize.of(indent),
      CM.indentUnit.of(tabs ? "\t" : " ".repeat(size)),
      wrap ? CM.EditorView.lineWrapping : [],
      line_numbers ? [] : unnumbered,
    ];
  }

  // A file's language is set again when the file is renamed, or picked in the status bar.
  const tongue = new CM.Compartment();
  // The languages to pick from, each with the endings it is told by. Keep in step with
  // `BY_ENDING` in scripts/editor/entry.js: the first ending is the one asked for.
  const LANGUAGES = [
    ["Plain text", "txt"],
    ["C", "c h"],
    ["C#", "cs"],
    ["C++", "cpp cc hpp"],
    ["CSS", "css"],
    ["Diff", "diff patch"],
    ["Dockerfile", "dockerfile"],
    ["Go", "go"],
    ["HTML", "html htm vue svelte"],
    ["INI", "ini properties conf gitignore"],
    ["Java", "java"],
    ["JavaScript", "js mjs cjs"],
    ["JavaScript JSX", "jsx"],
    ["JSON", "json jsonc"],
    ["Kotlin", "kt kts"],
    ["Lua", "lua"],
    ["Markdown", "md markdown"],
    ["PowerShell", "ps1 psm1 psd1"],
    ["Python", "py"],
    ["Ruby", "rb"],
    ["Rust", "rs"],
    ["Shell", "sh bash zsh"],
    ["SQL", "sql"],
    ["TOML", "toml lock"],
    ["TypeScript", "ts mts"],
    ["TypeScript JSX", "tsx"],
    ["XML", "xml svg csproj"],
    ["YAML", "yaml yml"],
  ].map(([label, endings]) => ({ label, endings: endings.split(" ") }));
  /// The language a file of this name is shown as, as `CM.language` tells it.
  const languageOf = (name) => {
    const lower = name.toLowerCase();
    const ending = lower.includes(".") ? lower.slice(lower.lastIndexOf(".") + 1) : lower;
    return LANGUAGES.find((l) => l.endings.includes(ending)) ?? LANGUAGES[0];
  };
  /// The name a tab's language is told by: the one picked, else its file's.
  const spokenAs = (tab) => (tab.picked ? `x.${tab.picked.endings[0]}` : tab.named);

  const dirty = (tab) => !tab.state.doc.eq(tab.saved) || tab.eol !== tab.savedEol;
  const current = () => tabs[at];
  const named = (tab) => `${view.projects[tab.project]?.name ?? "?"}/${tab.path}`;

  function stateOf(opened, name, extra = []) {
    return CM.EditorState.create({
      doc: opened.text,
      extensions: [
        extra,
        CM.keymap.of([
          { key: "Mod-s", run: () => (save(current()), true), preventDefault: true },
          { key: "Mod-g", run: CM.gotoLine, preventDefault: true },
          { key: "Mod-Shift-v", run: () => turn() },
          CM.indentWithTab,
        ]),
        CM.basicSetup,
        CM.lintGutter(),
        prefs.of(preferred(indentOf(opened.text))),
        CM.EditorState.readOnly.of(opened.read_only),
        tongue.of(CM.language(name)),
        theme,
        CM.syntaxHighlighting(colours),
        CM.EditorView.updateListener.of((update) => {
          if (update.selectionSet || update.docChanged) place();
          if (!update.docChanged || !current()) return;
          const was = dirty(current());
          current().state = update.state;
          if (was !== dirty(current())) paint();
          clearTimeout(settling);
          settling = setTimeout(drawPreview, 150);
        }),
      ],
    });
  }

  // In a shadow root: there CodeMirror keeps its styles in constructed style sheets. In the
  // page itself it would add a <style> element, which the content security policy refuses.
  const root = code.attachShadow({ mode: "open" });
  // In a box of its own, which is what is hidden: CodeMirror keeps its editor `display: flex`.
  const single = document.createElement("div");
  single.style.height = "100%";
  root.append(single);
  const cm = new CM.EditorView({ parent: single, root, state: CM.EditorState.create({ doc: "" }) });

  // A diff side by side: what was on the left, what is on the right, in two read-only editors
  // that scroll together. The tab's own state stays in `cm`, which is hidden meanwhile.
  const split = document.createElement("div");
  Object.assign(split.style, { display: "none", height: "100%" });
  root.append(split);
  const halves = [0, 1].map((side) => {
    const half = document.createElement("div");
    Object.assign(half.style, { flex: "1", minWidth: "0", height: "100%" });
    if (side) half.style.borderLeft = "1px solid var(--edge)";
    split.append(half);
    return new CM.EditorView({ parent: half, root, state: CM.EditorState.create({ doc: "" }) });
  });
  let syncing = false;
  halves.forEach((half, side) =>
    half.scrollDOM.addEventListener("scroll", () => {
      if (syncing) return;
      syncing = true;
      const other = halves[1 - side].scrollDOM;
      other.scrollTop = half.scrollDOM.scrollTop;
      other.scrollLeft = half.scrollDOM.scrollLeft;
      requestAnimationFrame(() => (syncing = false));
    }),
  );

  // Previews. A tab's `mode` is what is shown of it: its text, both, or the preview alone.
  const MODES = {
    text: { next: "split", icon: "lucide/columns-2", does: "Show the preview beside the text" },
    split: { next: "preview", icon: "lucide/eye", does: "Show the preview alone" },
    preview: { next: "text", icon: "lucide/code", does: "Show the text" },
  };
  // What the preview was last drawn from, and the wait for a pause in the typing.
  let previewed = null;
  let settling = null;

  /// The plugin that previews a tab, if one that is on does. Text a plugin shows has none.
  const previewOf = (tab) => (tab && !tab.key ? work.previews.find((p) => p.on() && p.takes((tab.picked ?? languageOf(tab.named)).label)) : undefined);
  const modeOf = (tab) => (previewOf(tab) ? (tab.mode ?? "text") : "text");

  /// Keep how far down the tab on show is. What is hidden has no place of its own to keep.
  function keepScroll(tab) {
    if (!code.hidden) tab.scroll = (tab.sides ? halves[0] : cm).scrollDOM.scrollTop;
    if (!preview.hidden) tab.previewScroll = preview.scrollTop;
  }

  /// Show the text, the preview or both, as the tab on show has it, and draw the preview again
  /// if the file is another or its text is.
  function drawPreview(again = false) {
    clearTimeout(settling);
    const tab = current();
    const mode = modeOf(tab);
    const wasHidden = code.hidden;
    sheet.dataset.mode = mode;
    sheet.dataset.with = previewOf(tab)?.id ?? "";
    code.hidden = mode === "preview";
    if (wasHidden && !code.hidden && tab) {
      cm.requestMeasure();
      (tab.sides ? halves[0] : cm).scrollDOM.scrollTop = tab.scroll ?? 0;
    }
    const top = !preview.hidden && previewed?.tab === tab ? preview.scrollTop : (tab?.previewScroll ?? 0);
    preview.hidden = mode === "text";
    if (mode === "text") {
      previewed = null;
      return preview.replaceChildren();
    }
    const doc = tab.state.doc;
    if (!again && previewed?.tab === tab && previewed.doc === doc && previewed.path === tab.path) return;
    previewOf(tab).draw(preview, { project: tab.project, path: tab.path, text: doc.toString() });
    preview.scrollTop = top;
    previewed = { tab, doc, path: tab.path };
  }
  work.repreview = () => drawPreview(true);

  const focusTab = (tab) => (modeOf(tab) === "preview" ? preview : tab.sides ? halves[1] : cm).focus();

  /// From the text to both, to the preview alone, and back. False if the tab has no preview.
  function turn() {
    const tab = current();
    if (!previewOf(tab)) return false;
    keepScroll(tab);
    tab.mode = MODES[modeOf(tab)].next;
    paint();
    focusTab(tab);
    return true;
  }
  preview.addEventListener("keydown", (e) => {
    if (e.ctrlKey && e.shiftKey && !e.altKey && e.key.toLowerCase() === "v" && turn()) e.preventDefault();
  });
  // Side by side the preview goes along with the text, as far down in all as that is.
  cm.scrollDOM.addEventListener("scroll", () => {
    if (sheet.dataset.mode !== "split") return;
    const { scrollTop, scrollHeight, clientHeight } = cm.scrollDOM;
    const room = scrollHeight - clientHeight;
    if (room > 0) preview.scrollTop = (scrollTop / room) * (preview.scrollHeight - preview.clientHeight);
  });

  /// Show the tab at `next`, keeping what the one before was like.
  function show(next) {
    if (current()) {
      current().state = cm.state;
      keepScroll(current());
    }
    at = next;
    const tab = current();
    drawTab(tab);
    if (tab) (tab.sides ? halves[0] : cm).scrollDOM.scrollTop = tab.scroll ?? 0;
    paint();
    work.place();
    if (tab) focusTab(tab);
  }

  /// Put a tab's state in the editor, or its two sides beside each other.
  function drawTab(tab) {
    if (tab) cm.setState(tab.state);
    split.style.display = tab?.sides ? "flex" : "none";
    single.style.display = tab?.sides ? "none" : "";
    if (tab?.sides) halves.forEach((half, side) => half.setState(tab.sides[side]));
  }

  // Diffs, drawn as the Git settings say (`view.git.diff`): "plain" is the text coloured as a
  // diff, "lines" puts added and removed lines on green and red, "words" also marks the words
  // that changed within them, "split" shows what was and what is side by side.

  /// The lines of a unified diff, each with its kind (head, hunk, same, del, add, note) and its
  /// number in the old and the new file.
  function diffLines(text) {
    const lines = [];
    let inHunk = false;
    let [old, now] = [0, 0];
    for (const line of text.split("\n")) {
      const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
      if (hunk) {
        [old, now] = [Number(hunk[1]), Number(hunk[2])];
        inHunk = true;
        lines.push({ kind: "hunk", text: line });
      } else if (!inHunk || line.startsWith("diff ") || line.startsWith("commit ")) {
        inHunk = false;
        lines.push({ kind: "head", text: line });
      } else if (line.startsWith("+")) lines.push({ kind: "add", text: line, now: now++ });
      else if (line.startsWith("-")) lines.push({ kind: "del", text: line, old: old++ });
      else if (line.startsWith("\\")) lines.push({ kind: "note", text: line });
      else lines.push({ kind: "same", text: line, old: old++, now: now++ });
    }
    return lines;
  }

  /// Removed lines paired with the added lines that follow them, in order: [del, add] indexes.
  function pairs(lines) {
    const out = [];
    for (let i = 0; i < lines.length; ) {
      if (lines[i].kind !== "del") {
        i++;
        continue;
      }
      const dels = [];
      while (lines[i]?.kind === "del") dels.push(i++);
      const adds = [];
      while (lines[i]?.kind === "add") adds.push(i++);
      dels.forEach((d, k) => k < adds.length && out.push([d, adds[k]]));
    }
    return out;
  }

  /// What changed between two lines, word by word: the [from, to] ranges in each that are not
  /// in the other. Long lines are left whole.
  function wordChanges(a, b) {
    const split = (text) => text.match(/\w+|\s+|[^\w\s]/g) ?? [];
    const [x, y] = [split(a), split(b)];
    if (x.length * y.length > 40000) return [[[0, a.length]], [[0, b.length]]];
    // The longest common run of words, as a table from the end.
    const table = Array.from({ length: x.length + 1 }, () => new Uint16Array(y.length + 1));
    for (let i = x.length - 1; i >= 0; i--)
      for (let j = y.length - 1; j >= 0; j--)
        table[i][j] = x[i] === y[j] ? table[i + 1][j + 1] + 1 : Math.max(table[i + 1][j], table[i][j + 1]);
    const ranges = [[], []];
    const mark = (side, from, to) => {
      const last = ranges[side].at(-1);
      if (last && last[1] === from) last[1] = to;
      else ranges[side].push([from, to]);
    };
    let [i, j, at, bt] = [0, 0, 0, 0];
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) {
        at += x[i++].length;
        bt += y[j++].length;
      } else if (j >= y.length || (i < x.length && table[i + 1][j] >= table[i][j + 1])) {
        mark(0, at, (at += x[i++].length));
      } else mark(1, bt, (bt += y[j++].length));
    }
    // Spaces alone are no change worth marking.
    const real = (text) => ([from, to]) => text.slice(from, to).trim();
    return [ranges[0].filter(real(a)), ranges[1].filter(real(b))];
  }

  /// The marks of a diff as one text, `words` with the changed words too.
  function diffMarks(text, words) {
    const lines = diffLines(text);
    const marks = [];
    const starts = [];
    let pos = 0;
    lines.forEach((line, i) => {
      starts[i] = pos;
      pos += line.text.length + 1;
      if (["add", "del", "hunk", "head"].includes(line.kind)) marks.push(CM.Decoration.line({ class: `cm-diff-${line.kind}` }).range(starts[i]));
    });
    if (words)
      for (const [d, a] of pairs(lines)) {
        const [was, is] = wordChanges(lines[d].text.slice(1), lines[a].text.slice(1));
        for (const [from, to] of was) marks.push(CM.Decoration.mark({ class: "cm-diff-del-word" }).range(starts[d] + 1 + from, starts[d] + 1 + to));
        for (const [from, to] of is) marks.push(CM.Decoration.mark({ class: "cm-diff-add-word" }).range(starts[a] + 1 + from, starts[a] + 1 + to));
      }
    return CM.EditorView.decorations.of(CM.Decoration.set(marks, true));
  }

  /// A diff as two texts side by side, lined up: each change's lines across from each other,
  /// the shorter side filled out. Each side is shown in the language of `path`, numbered as the
  /// file is, with the words that changed marked.
  function sides(text, path) {
    const lines = diffLines(text);
    const rows = [[], []];
    const put = (side, line, kind, number = "") => rows[side].push({ line, kind, number });
    const across = (left, right) => (put(0, ...left), put(1, ...right));
    for (let i = 0; i < lines.length; ) {
      const line = lines[i];
      if (line.kind === "del" || line.kind === "add") {
        const dels = [];
        while (lines[i]?.kind === "del") dels.push(lines[i++]);
        const adds = [];
        while (lines[i]?.kind === "add") adds.push(lines[i++]);
        for (let k = 0; k < Math.max(dels.length, adds.length); k++) {
          const del = dels[k];
          const add = adds[k];
          across(del ? [del.text.slice(1), "del", del.old] : ["", "filler"], add ? [add.text.slice(1), "add", add.now] : ["", "filler"]);
          if (del && add) {
            const [was, is] = wordChanges(del.text.slice(1), add.text.slice(1));
            rows[0].at(-1).words = was;
            rows[1].at(-1).words = is;
          }
        }
        continue;
      }
      i++;
      if (line.kind === "same") across([line.text.slice(1), "same", line.old], [line.text.slice(1), "same", line.now]);
      else if (line.kind === "hunk") across([line.text, "hunk"], [line.text, "hunk"]);
      else if (line.kind === "head" && !/^(index |\+\+\+ |--- )/.test(line.text) && line.text)
        across([line.text, "head"], [line.text, "head"]);
    }
    return rows.map((side) => {
      const marks = [];
      let pos = 0;
      for (const row of side) {
        if (row.kind !== "same") marks.push(CM.Decoration.line({ class: `cm-diff-${row.kind}` }).range(pos));
        for (const [from, to] of row.words ?? [])
          marks.push(CM.Decoration.mark({ class: `cm-diff-${row.kind}-word` }).range(pos + from, pos + to));
        pos += row.line.length + 1;
      }
      return CM.EditorState.create({
        doc: side.map((row) => row.line).join("\n"),
        extensions: [
          CM.lineNumbers({ formatNumber: (n) => String(side[n - 1]?.number ?? "") }),
          CM.drawSelection(),
          CM.EditorState.tabSize.of(view.editor.indent),
          CM.EditorState.readOnly.of(true),
          CM.language(leaf(path)),
          theme,
          CM.syntaxHighlighting(colours),
          CM.EditorView.decorations.of(CM.Decoration.set(marks, true)),
        ],
      });
    });
  }

  function take(tab, opened, language = leaf(tab.path)) {
    Object.assign(tab, {
      state: stateOf(opened, language),
      named: language,
      saved: null,
      stamp: opened.stamp,
      readOnly: opened.read_only,
      note: opened.note,
      indent: indentOf(opened.text),
      eol: opened.text.includes("\r\n") ? "\r\n" : "\n",
      encoding: opened.note.startsWith("Not UTF-8") ? "Not UTF-8" : "UTF-8",
      stale: false,
      gone: false,
    });
    tab.saved = tab.state.doc;
    tab.savedEol = tab.eol;
    if (tab.picked) tab.state = tab.state.update({ effects: tongue.reconfigure(CM.language(spokenAs(tab))) }).state;
    lint(tab);
  }

  /// Put the plugins' problems in a file's tab (`work.lints`). CodeMirror moves them along as
  /// the text is typed in. Their messages are shown as text, never HTML.
  function lint(tab) {
    if (!tab || tab.key) return;
    const live = tab === current() && !tab.sides && cm.state.doc === tab.state.doc;
    const state = live ? cm.state : tab.state;
    const doc = state.doc;
    const at = (line, col) => {
      const row = doc.line(Math.min(Math.max(line || 1, 1), doc.lines));
      return Math.min(row.from + Math.max(col || 1, 1) - 1, row.to);
    };
    const found = work.lints.flatMap((give) => give(tab.project, tab.path) ?? []).map((p) => {
      const from = at(p.line, p.col);
      return { from, to: Math.max(from, at(p.end_line ?? p.line, p.end_col ?? p.col)), severity: p.severity, message: p.message, source: p.source };
    });
    const spec = CM.setDiagnostics(state, found);
    if (live) {
      cm.dispatch(spec);
      tab.state = cm.state;
    } else tab.state = state.update(spec).state;
  }
  work.relint = () => tabs.forEach(lint);

  /// Put the cursor at a line and column of the file shown, counted from 1, and scroll to it.
  function goTo(line, col = 1) {
    const tab = current();
    if (!line || !tab || tab.key || tab.sides) return;
    // The line is in the text, so that is shown.
    if (modeOf(tab) === "preview") {
      tab.mode = "text";
      paint();
    }
    const doc = cm.state.doc;
    const row = doc.line(Math.min(Math.max(line, 1), doc.lines));
    const pos = Math.min(row.from + Math.max(col, 1) - 1, row.to);
    cm.dispatch({ selection: { anchor: pos }, effects: CM.EditorView.scrollIntoView(pos, { y: "center" }) });
    cm.focus();
  }

  /// Show text a plugin made, read-only, in a tab of its own: `key` finds it again, `title` is
  /// its name, `language` a file name its language is told by (`x.diff`). An open one gets the
  /// new text and is shown only if `focus`.
  work.openText = (key, project, title, text, language, focus = true) => {
    problem = "";
    const opened = { text, read_only: true, stamp: "", note: "Read-only" };
    const there = tabs.findIndex((tab) => tab.key === key);
    if (there >= 0) {
      const tab = tabs[there];
      if (tab.state.doc.toString() !== text) {
        tab.state = stateOf(opened, language);
        Object.assign(tab, { named: language, saved: tab.state.doc });
        if (tab === current()) cm.setState(tab.state);
      }
      if (focus) show(there);
      return;
    }
    if (!focus) return;
    const tab = { key, project, path: title };
    take(tab, opened, language);
    tabs.push(tab);
    if (!work.isOpen()) work.toggle(true);
    show(tabs.length - 1);
  };

  /// Show a diff (`git diff` of `path`) read-only in a tab of its own, drawn in the style the
  /// Git settings say. As `openText`, an open one is brought up to date and shown only if
  /// `focus`, and drawn again when the style has changed.
  work.openDiff = (key, project, title, text, path, focus = true) => {
    problem = "";
    const style = view?.git?.diff ?? "lines";
    const opened = { text, read_only: true, stamp: "", note: "Read-only" };
    const drawn = (tab) => {
      tab.state = stateOf(opened, "x.diff", style === "lines" || style === "words" ? diffMarks(text, style === "words") : []);
      Object.assign(tab, { named: "x.diff", saved: tab.state.doc, style, sides: style === "split" ? sides(text, path) : null });
    };
    const there = tabs.findIndex((tab) => tab.key === key);
    if (there >= 0) {
      const tab = tabs[there];
      if (tab.state.doc.toString() !== text || tab.style !== style) {
        drawn(tab);
        if (tab === current()) drawTab(tab);
      }
      if (focus) show(there);
      return;
    }
    if (!focus) return;
    const tab = { key, project, path: title };
    take(tab, opened, "x.diff");
    drawn(tab);
    tabs.push(tab);
    if (!work.isOpen()) work.toggle(true);
    show(tabs.length - 1);
  };

  /// Whether a plugin's text tab is open, by its key.
  work.textOpen = (key) => tabs.some((tab) => tab.key === key);

  /// Open a file in a tab, or show the open one; at a line and column if given.
  work.openFile = async (project, path, line = 0, col = 1) => {
    problem = "";
    const there = tabs.findIndex((tab) => !tab.key && tab.project === project && tab.path === path);
    if (there >= 0) return show(there), goTo(line, col);
    try {
      const tab = { project, path };
      take(tab, await invoke("ws_read", { project, path }));
      tabs.push(tab);
      if (!work.isOpen()) work.toggle(true);
      show(tabs.length - 1);
      goTo(line, col);
    } catch (e) {
      problem = `${leaf(path)}: ${e}`;
      paint();
    }
  };

  /// Read a tab's file again, dropping what was typed.
  async function reload(tab) {
    try {
      take(tab, await invoke("ws_read", { project: tab.project, path: tab.path }));
      if (tab === current()) cm.setState(tab.state);
    } catch (e) {
      tab.gone = true;
    }
    paint();
  }

  /// Save a tab. A file that changed on disk since it was read is asked about first.
  async function save(tab, force = false) {
    if (!tab || tab.readOnly || tab.saving) return false;
    if (tab === current()) tab.state = cm.state;
    const doc = tab.state.doc;
    const args = { project: tab.project, path: tab.path };
    tab.saving = true;
    problem = "";
    try {
      // Deleted meanwhile: it is made again.
      if (tab.gone) await invoke("ws_create", { ...args, dir: false }).catch(() => {});
      const text = doc.sliceString(0, doc.length, tab.eol);
      const done = await invoke("ws_write", { ...args, text, since: tab.stamp, force: force || tab.gone });
      if (done.how === "changed") {
        ask(`${leaf(tab.path)} changed on disk since you opened it.`, [
          ["Overwrite", () => save(tab, true), true],
          ["Reload", () => reload(tab)],
          ["Cancel"],
        ]);
        return false;
      }
      Object.assign(tab, { saved: doc, savedEol: tab.eol, stamp: done.stamp, stale: false, gone: false });
      for (const told of work.saved) told(tab.project, tab.path);
      return true;
    } catch (e) {
      problem = `Not saved: ${e}`;
      return false;
    } finally {
      tab.saving = false;
      paint();
    }
  }

  function drop(i) {
    tabs.splice(i, 1);
    const next = Math.min(at > i ? at - 1 : at, tabs.length - 1);
    at = -1;
    show(next);
  }

  function close(i) {
    const tab = tabs[i];
    if (!tab) return;
    if (!dirty(tab)) return drop(i);
    ask(`${leaf(tab.path)} has changes that are not saved.`, [
      ["Don't save", () => drop(tabs.indexOf(tab)), true],
      ["Save", async () => (await save(tab)) && drop(tabs.indexOf(tab))],
      ["Cancel"],
    ]);
  }

  /// Before something that closes every file (`what`, as in "Opening another conversation"):
  /// asks about unsaved changes, then runs `go`. True if it took the matter over.
  work.unsaved = (what, go) => {
    const open = tabs.filter(dirty);
    if (!open.length) return false;
    const which = open.length === 1 ? `${leaf(open[0].path)} has` : `${open.length} files have`;
    ask(`${which} changes that are not saved. ${what} closes ${open.length === 1 ? "it" : "them"}.`, [
      [
        "Don't save",
        () => {
          for (const tab of open) Object.assign(tab, { saved: tab.state.doc, savedEol: tab.eol });
          go();
        },
        true,
      ],
      [
        "Save all",
        async () => {
          for (const tab of open) if (!(await save(tab))) return;
          go();
        },
      ],
      ["Cancel"],
    ]);
    return true;
  };

  /// Put the place in the open file, and what is selected there, in the message box: nothing
  /// is sent until you send it.
  function askTable() {
    const tab = current();
    if (!tab) return;
    const state = cm.state;
    const { from, to } = state.selection.main;
    const [first, last] = [state.doc.lineAt(from).number, state.doc.lineAt(to).number];
    const lines = first === last ? `${first}` : `${first}-${last}`;
    const chosen = state.sliceDoc(from, to);
    const fence = chosen.includes("```") ? "~~~~" : "```";
    const quote = chosen.trim() ? `\n${fence}\n${chosen.replace(/\n$/, "")}\n${fence}` : "";
    const typed = $("typed");
    const now = typed.value.trimEnd();
    typed.value = `${now ? `${now}\n` : ""}${named(tab)}:${lines}${quote}\n`;
    sendable();
    grow();
    typed.focus();
    typed.setSelectionRange(typed.value.length, typed.value.length);
  }

  /// Set the language of the tab on show, or go back to its file's with `null`.
  function speak(picked) {
    const tab = current();
    if (!tab) return;
    tab.picked = picked && picked !== languageOf(tab.named) ? picked : null;
    cm.dispatch({ effects: tongue.reconfigure(CM.language(spokenAs(tab))) });
    tab.state = cm.state;
    paint();
    cm.focus();
  }

  // The status bar's parts that follow the cursor, kept to be updated without the rest.
  const where = make("button", "where");
  where.title = "Go to line · Ctrl+G";
  where.onclick = () => (CM.gotoLine(cm), undefined);
  const chosen = make("span", "chosen");
  const count = make("span");

  /// Where the cursor is, and how much is selected.
  function place() {
    const state = cm.state;
    const main = state.selection.main;
    const line = state.doc.lineAt(main.head);
    where.textContent = `Ln ${line.number}, Col ${main.head - line.from + 1}`;
    const picked = state.selection.ranges.reduce((n, r) => n + r.to - r.from, 0);
    const ranges = state.selection.ranges.length;
    chosen.textContent = picked
      ? `${picked} selected${ranges > 1 ? ` in ${ranges}` : ""}`
      : ranges > 1
        ? `${ranges} cursors`
        : "";
    chosen.hidden = !chosen.textContent;
    count.textContent = `${state.doc.lines} lines`;
  }

  function paintStatus(tab) {
    status.hidden = !tab;
    where.disabled = modeOf(tab) === "preview";
    if (!tab) return status.replaceChildren();
    const { tabs, size } = indentFor(tab.indent);
    const indent = make("span", "", tabs ? "Tabs" : `Spaces: ${size}`);
    indent.title = tabs ? "Tab indents with a tab" : `Tab indents by ${size} space${size === 1 ? "" : "s"}`;
    const ends = make("button", "", tab.eol === "\r\n" ? "CRLF" : "LF");
    ends.title = "Line ends the file is saved with: click to switch";
    ends.disabled = tab.readOnly;
    ends.onclick = () => {
      tab.eol = tab.eol === "\r\n" ? "\n" : "\r\n";
      paint();
    };
    const encoding = make("span", "", tab.encoding);
    const pick = make("select", "language");
    pick.title = "Language: how the file is coloured";
    const auto = languageOf(tab.named);
    for (const language of LANGUAGES) {
      const option = make("option", "", language === auto ? `${language.label} (by name)` : language.label);
      option.value = language.label;
      pick.append(option);
    }
    pick.value = (tab.picked ?? auto).label;
    pick.onchange = () => speak(LANGUAGES.find((l) => l.label === pick.value));
    place();
    status.replaceChildren(where, chosen, make("span", "gap"), count, indent, encoding, ends, pick);
  }

  function paint() {
    pane.hidden = !tabs.length;
    const strip = tabStrip(
      tabs.map((tab, i) => ({
        name: leaf(tab.path),
        title: `${named(tab)}${dirty(tab) ? " · not saved" : ""}${tab.gone ? " · deleted on disk" : ""}`,
        on: i === at,
        classes: [dirty(tab) && "dirty", tab.gone && "gone"],
        face: make("i", "dot"),
      })),
      { show: (i) => i !== at && show(i), close, shut: "Close" },
    );
    const tab = current();
    const said = make("span", "said");
    said.textContent = problem || (tab?.gone ? "Deleted on disk" : tab?.stale ? "Changed on disk" : (tab?.note ?? ""));
    said.classList.toggle("warn", !!problem || !!tab?.gone || !!tab?.stale);
    const tools = make("div", "tools", said);
    if (tab?.stale) {
      const again = make("button", "", "Reload");
      again.title = "Read the file again: what you typed is dropped";
      again.onclick = () => reload(tab);
      tools.append(again);
    }
    const table = make("button", "square", symbol("lucide/message-square-quote"));
    table.title = "Ask the table about this: puts the file, the lines and what is selected in the message box";
    table.onclick = askTable;
    table.disabled = modeOf(tab) === "preview";
    const keep = make("button", "square", symbol("lucide/save"));
    keep.title = "Save · Ctrl+S";
    keep.disabled = !tab || tab.readOnly || (!dirty(tab) && !tab.gone);
    keep.onclick = () => save(tab);
    if (previewOf(tab)) {
      const { icon, does } = MODES[modeOf(tab)];
      const turns = make("button", "square", symbol(icon));
      turns.title = `${does} · Ctrl+Shift+V`;
      turns.onclick = turn;
      tools.append(turns);
    }
    tools.append(table, keep);
    const scrolled = bar.firstElementChild?.scrollLeft ?? 0;
    bar.replaceChildren(strip, tools);
    strip.scrollLeft = scrolled;
    strip.querySelector(".on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    paintStatus(tab);
    drawPreview();
    // The app holds the window open while there is something to save.
    const count = tabs.filter(dirty).length;
    if (count !== told) invoke("ws_unsaved", { count: (told = count) }).catch(() => {});
  }

  work.parts.push(() => tabs.length > 0);

  // The Editor settings changed: every open tab takes them, its text and undo as they were.
  let preferredAs = "";
  work.states.push(() => {
    const now = JSON.stringify(view.editor);
    if (now === preferredAs) return;
    preferredAs = now;
    for (const tab of tabs) {
      const effects = prefs.reconfigure(preferred(tab.indent));
      if (tab === current()) {
        cm.dispatch({ effects });
        tab.state = cm.state;
      } else tab.state = tab.state.update({ effects }).state;
    }
    paint();
  });

  // A plugin that previews files was turned on or off.
  work.states.push(() => {
    if ((sheet.dataset.with ?? "") === (previewOf(current())?.id ?? "")) return;
    paint();
  });

  // Another conversation, or other projects: its files are closed. Unsaved changes were asked
  // about before it came to this (`work.unsaved`).
  work.resets.push(() => {
    tabs.length = 0;
    at = -1;
    problem = "";
    paint();
  });

  // Something changed in a folder: an open file of it that is as it was saved follows the
  // disk, one with changes is marked.
  work.changes.push(async (changes) => {
    for (const tab of [...tabs]) {
      if (tab.key || tab.saving || !changes.some(([project, dir]) => project === tab.project && dir === folderOf(tab.path))) continue;
      let stamp = null;
      try {
        stamp = await invoke("ws_stamp", { project: tab.project, path: tab.path });
      } catch (e) {
        // Deleted, or moved away.
      }
      if (!tabs.includes(tab) || tab.saving) continue;
      if (stamp === null) tab.gone = true;
      else if (stamp !== tab.stamp || tab.gone) {
        if (dirty(tab)) Object.assign(tab, { stale: true, gone: false });
        else await reload(tab);
      }
    }
    paint();
  });

  // Renamed in the tree: its tab follows, and those of the files in a renamed folder.
  work.moved.push((project, from, to) => {
    for (const tab of tabs) {
      if (tab.key || tab.project !== project || (tab.path !== from && !tab.path.startsWith(`${from}/`))) continue;
      tab.path = to + tab.path.slice(from.length);
      tab.named = leaf(tab.path);
      const effects = tongue.reconfigure(CM.language(spokenAs(tab)));
      if (tab === current()) cm.dispatch({ effects });
      else tab.state = tab.state.update({ effects }).state;
    }
    paint();
  });

  // Deleted in the tree: closed, unless it holds changes that are not saved.
  work.gone.push((project, path) => {
    for (const tab of [...tabs]) {
      if (tab.key || tab.project !== project || (tab.path !== path && !tab.path.startsWith(`${path}/`))) continue;
      if (dirty(tab)) tab.gone = true;
      else drop(tabs.indexOf(tab));
    }
    paint();
  });

  // The window is asked to close while files have unsaved changes.
  listen("closing", () => work.unsaved("Closing the window", () => invoke("quit")) || invoke("quit"));

  paint();
})();
