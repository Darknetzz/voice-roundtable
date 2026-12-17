// The editor: files of the conversation's projects in tabs, drawn by CodeMirror
// (`vendor/codemirror.js`, the global `CM`). A file's text reaches the page only through it,
// never as HTML. Files are read and saved through the app's own commands (`ws_read`,
// `ws_write`), named by project index and a path inside the project.

(() => {
  const work = window.work;
  const { make, symbol, leaf } = work;
  const parent = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");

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
  const code = make("div");
  code.id = "code";
  pane.append(bar, code);
  $("work-main").append(pane);

  // The app's own colours, so the editor looks like the rest of the window.
  const theme = CM.EditorView.theme(
    {
      "&": { height: "100%", backgroundColor: "var(--back)", color: "var(--text)", fontSize: "13px" },
      "&.cm-focused": { outline: "none" },
      ".cm-scroller": { fontFamily: 'Consolas, "Cascadia Mono", monospace', lineHeight: "1.45" },
      // The window lets only messages be selected: a file's text can be too.
      ".cm-content": { caretColor: "var(--text)", userSelect: "text" },
      ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--text)" },
      "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground": {
        backgroundColor: "#2f4b6b",
      },
      ".cm-gutters": { backgroundColor: "var(--back)", color: "var(--weak)", border: "none" },
      ".cm-activeLine": { backgroundColor: "rgb(255 255 255 / 0.04)" },
      ".cm-activeLineGutter": { backgroundColor: "rgb(255 255 255 / 0.06)", color: "var(--text)" },
      ".cm-panels": { backgroundColor: "var(--panel)", color: "var(--text)" },
      ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--edge)" },
      ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--edge)" },
      ".cm-searchMatch": { backgroundColor: "rgb(255 179 71 / 0.25)", outline: "1px solid rgb(255 179 71 / 0.45)" },
      ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "rgb(90 170 255 / 0.4)" },
      ".cm-selectionMatch": { backgroundColor: "rgb(255 255 255 / 0.1)" },
      "&.cm-focused .cm-matchingBracket, &.cm-focused .cm-nonmatchingBracket": {
        backgroundColor: "rgb(255 255 255 / 0.14)",
        outline: "none",
      },
      ".cm-foldPlaceholder": { backgroundColor: "var(--button)", border: "none", color: "var(--weak)" },
      ".cm-tooltip": { backgroundColor: "var(--panel)", border: "1px solid var(--edge)", color: "var(--text)" },
      ".cm-tooltip-autocomplete ul li[aria-selected]": { backgroundColor: "#2f4b6b", color: "var(--text)" },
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
    { tag: [t.keyword, t.modifier, t.operatorKeyword, t.controlKeyword, t.definitionKeyword], color: "#c792ea" },
    { tag: [t.string, t.special(t.string), t.regexp, t.inserted], color: "#a5d6a7" },
    { tag: [t.number, t.bool, t.atom, t.null, t.unit], color: "#f0a67a" },
    { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: "#7d8590", fontStyle: "italic" },
    { tag: [t.typeName, t.className, t.namespace, t.tagName], color: "#ffcb6b" },
    { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName, t.labelName], color: "#82aaff" },
    { tag: [t.propertyName, t.attributeName], color: "#8fd3e8" },
    { tag: [t.operator, t.punctuation, t.separator, t.bracket], color: "#b8c0cc" },
    { tag: [t.meta, t.annotation, t.processingInstruction], color: "#9aa5b1" },
    { tag: [t.heading], color: "#82aaff", fontWeight: "bold" },
    { tag: [t.link, t.url], color: "#8fd3e8", textDecoration: "underline" },
    { tag: [t.emphasis], fontStyle: "italic" },
    { tag: [t.strong], fontWeight: "bold" },
    { tag: [t.deleted, t.invalid], color: "#f07178" },
  ]);
  // A file's language is set again when the file is renamed.
  const tongue = new CM.Compartment();

  const dirty = (tab) => !tab.state.doc.eq(tab.saved);
  const current = () => tabs[at];
  const named = (tab) => `${view.projects[tab.project]?.name ?? "?"}/${tab.path}`;

  function stateOf(opened, name) {
    return CM.EditorState.create({
      doc: opened.text,
      extensions: [
        CM.keymap.of([
          { key: "Mod-s", run: () => (save(current()), true), preventDefault: true },
          { key: "Mod-g", run: CM.gotoLine, preventDefault: true },
          CM.indentWithTab,
        ]),
        CM.basicSetup,
        CM.indentUnit.of("    "),
        CM.EditorState.readOnly.of(opened.read_only),
        tongue.of(CM.language(name)),
        theme,
        CM.syntaxHighlighting(colours),
        CM.EditorView.updateListener.of((update) => {
          if (!update.docChanged || !current()) return;
          const was = dirty(current());
          current().state = update.state;
          if (was !== dirty(current())) paint();
        }),
      ],
    });
  }

  // In a shadow root: there CodeMirror keeps its styles in constructed style sheets. In the
  // page itself it would add a <style> element, which the content security policy refuses.
  const root = code.attachShadow({ mode: "open" });
  const cm = new CM.EditorView({ parent: root, root, state: CM.EditorState.create({ doc: "" }) });

  /// Show the tab at `next`, keeping what the one before was like.
  function show(next) {
    if (current()) {
      current().state = cm.state;
      current().scroll = cm.scrollDOM.scrollTop;
    }
    at = next;
    const tab = current();
    if (tab) {
      cm.setState(tab.state);
      cm.scrollDOM.scrollTop = tab.scroll ?? 0;
    }
    paint();
    work.place();
    if (tab) cm.focus();
  }

  function take(tab, opened, language = leaf(tab.path)) {
    Object.assign(tab, {
      state: stateOf(opened, language),
      saved: null,
      stamp: opened.stamp,
      readOnly: opened.read_only,
      note: opened.note,
      eol: opened.text.includes("\r\n") ? "\r\n" : "\n",
      stale: false,
      gone: false,
    });
    tab.saved = tab.state.doc;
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
        tab.saved = tab.state.doc;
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

  /// Whether a plugin's text tab is open, by its key.
  work.textOpen = (key) => tabs.some((tab) => tab.key === key);

  work.openFile = async (project, path) => {
    problem = "";
    const there = tabs.findIndex((tab) => !tab.key && tab.project === project && tab.path === path);
    if (there >= 0) return show(there);
    try {
      const tab = { project, path };
      take(tab, await invoke("ws_read", { project, path }));
      tabs.push(tab);
      if (!work.isOpen()) work.toggle(true);
      show(tabs.length - 1);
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
        work.ask(`${leaf(tab.path)} changed on disk since you opened it.`, [
          ["Overwrite", () => save(tab, true), true],
          ["Reload", () => reload(tab)],
          ["Cancel"],
        ]);
        return false;
      }
      Object.assign(tab, { saved: doc, stamp: done.stamp, stale: false, gone: false });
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
    work.ask(`${leaf(tab.path)} has changes that are not saved.`, [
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
    work.ask(`${which} changes that are not saved. ${what} closes ${open.length === 1 ? "it" : "them"}.`, [
      [
        "Don't save",
        () => {
          for (const tab of open) tab.saved = tab.state.doc;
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

  function paint() {
    pane.hidden = !tabs.length;
    const strip = make("div", "strip");
    tabs.forEach((tab, i) => {
      const button = make("button", "tab");
      button.classList.toggle("on", i === at);
      button.classList.toggle("dirty", dirty(tab));
      button.classList.toggle("gone", !!tab.gone);
      const name = make("span");
      name.textContent = leaf(tab.path);
      const shut = make("i", "icon shut");
      icon(shut, "x");
      shut.title = "Close";
      shut.onclick = (e) => {
        e.stopPropagation();
        close(i);
      };
      button.append(make("i", "dot"), name, shut);
      button.title = `${named(tab)}${dirty(tab) ? " · not saved" : ""}${tab.gone ? " · deleted on disk" : ""}`;
      button.onclick = () => i !== at && show(i);
      button.onauxclick = (e) => e.button === 1 && close(i);
      strip.append(button);
    });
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
    const keep = make("button", "square", symbol("lucide/save"));
    keep.title = "Save · Ctrl+S";
    keep.disabled = !tab || tab.readOnly || (!dirty(tab) && !tab.gone);
    keep.onclick = () => save(tab);
    tools.append(table, keep);
    const scrolled = bar.firstElementChild?.scrollLeft ?? 0;
    bar.replaceChildren(strip, tools);
    strip.scrollLeft = scrolled;
    strip.querySelector(".on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    // The app holds the window open while there is something to save.
    const count = tabs.filter(dirty).length;
    if (count !== told) invoke("ws_unsaved", { count: (told = count) }).catch(() => {});
  }

  work.parts.push(() => tabs.length > 0);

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
      if (tab.key || tab.saving || !changes.some(([project, dir]) => project === tab.project && dir === parent(tab.path))) continue;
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
      const effects = tongue.reconfigure(CM.language(leaf(tab.path)));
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
