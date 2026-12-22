// The terminals: shells in a project's folder, in tabs, drawn by xterm.js
// (`vendor/xterm.js`). What is typed and printed goes through the app's own commands and
// events (`term_open`, `term_write`, `term`, `term-exit`); a terminal starts in a folder named
// by project index and a path inside the project. Nothing printed here is sent to the seats.

(() => {
  const work = window.work;

  // Each open terminal: its number at the app (none until it started), xterm's own object,
  // the element it draws in and the name on its tab.
  const terms = [];
  let at = -1;
  let problem = "";

  const pane = make("div");
  pane.id = "terms";
  const grip = make("div");
  grip.id = "terms-grip";
  grip.title = "Drag to resize";
  const bar = make("div");
  bar.id = "term-tabs";
  bar.className = "tabbar";
  const hosts = make("div");
  hosts.id = "term-hosts";
  pane.append(grip, bar, hosts);
  pane.hidden = true;

  // The app's colours for the window, the usual sixteen for what programs print. xterm wants
  // them plain, so each is worked out by the page first: a theme's may be a color-mix().
  const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const probe = make("i");
  probe.hidden = true;
  document.body.append(probe);
  const colour = (name) => ((probe.style.color = `var(${name})`), getComputedStyle(probe).color);
  const theme = () => ({
    background: colour("--back"),
    foreground: colour("--text"),
    cursor: colour("--text"),
    cursorAccent: colour("--back"),
    selectionBackground: colour("--select"),
    selectionInactiveBackground: colour("--select"),
    scrollbarSliderBackground: colour("--scroll"),
    scrollbarSliderHoverBackground: colour("--weak"),
    scrollbarSliderActiveBackground: colour("--weak"),
    black: colour("--ansi-black"),
    red: colour("--ansi-red"),
    green: colour("--ansi-green"),
    yellow: colour("--ansi-yellow"),
    blue: colour("--ansi-blue"),
    magenta: colour("--ansi-magenta"),
    cyan: colour("--ansi-cyan"),
    white: colour("--ansi-white"),
    brightBlack: colour("--ansi-bright-black"),
    brightRed: colour("--ansi-bright-red"),
    brightGreen: colour("--ansi-bright-green"),
    brightYellow: colour("--ansi-bright-yellow"),
    brightBlue: colour("--ansi-bright-blue"),
    brightMagenta: colour("--ansi-bright-magenta"),
    brightCyan: colour("--ansi-bright-cyan"),
    brightWhite: colour("--ansi-bright-white"),
  });

  const current = () => terms[at];
  const bytes = (base64) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

  /// Make the terminal on show as big as its place, and tell its shell.
  function fit() {
    const term = current();
    if (!term || pane.hidden || !term.host.offsetWidth || !term.host.offsetHeight) return;
    term.fitter.fit();
  }

  // A new theme or code font: every terminal takes it.
  document.addEventListener("appearance", () => {
    for (const term of terms) {
      term.xterm.options.theme = theme();
      term.xterm.options.fontFamily = css("--code-font");
      term.xterm.options.fontSize = parseFloat(css("--code-size")) || 13;
    }
    fit();
  });

  // The Terminals settings, as xterm calls them.
  const chosen = () => ({
    scrollback: view.terminal.scrollback,
    cursorStyle: view.terminal.cursor,
    cursorBlink: view.terminal.blink,
  });
  let chosenAs = "";
  work.states.push(() => {
    const now = JSON.stringify(chosen());
    if (now === chosenAs) return;
    chosenAs = now;
    for (const term of terms) Object.assign(term.xterm.options, chosen());
  });

  function show(next) {
    at = next;
    terms.forEach((term, i) => (term.host.hidden = i !== at));
    paint();
    work.place();
    requestAnimationFrame(() => {
      fit();
      current()?.xterm.focus();
    });
  }

  function close(i) {
    const term = terms[i];
    if (!term) return;
    if (term.id !== null && !term.ended) invoke("term_close", { id: term.id });
    term.watch.disconnect();
    term.xterm.dispose();
    term.host.remove();
    terms.splice(i, 1);
    show(Math.min(at > i ? at - 1 : at, terms.length - 1));
  }

  /// A terminal in a folder of a project: the project's own folder for an empty path.
  work.openTerminal = async (project, path = "") => {
    problem = "";
    const host = make("div", "term");
    hosts.append(host);
    const xterm = new Terminal({
      fontFamily: css("--code-font"),
      fontSize: parseFloat(css("--code-size")) || 13,
      ...chosen(),
      theme: theme(),
    });
    const fitter = new FitAddon.FitAddon();
    xterm.loadAddon(fitter);
    xterm.open(host);
    // Drawn on a canvas. xterm's other way of drawing needs <style> elements made as it runs,
    // which the content security policy refuses.
    const canvas = new WebglAddon.WebglAddon();
    canvas.onContextLoss(() => canvas.dispose());
    xterm.loadAddon(canvas);
    const name = path ? leaf(path) : (view.projects[project]?.name ?? "terminal");
    const term = { id: null, xterm, fitter, host, name, ended: false, early: [] };
    // Ctrl+C copies what is selected, and stops the program when nothing is; Ctrl+V pastes.
    xterm.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown" || !e.ctrlKey || e.altKey) return true;
      const key = e.key.toLowerCase();
      if (key === "c" && xterm.hasSelection()) {
        navigator.clipboard.writeText(xterm.getSelection()).catch(() => {});
        xterm.clearSelection();
        return false;
      }
      // The paste itself arrives as a paste in xterm's own box.
      return key !== "v";
    });
    // Copied once the selection has settled, not at each step of a drag.
    let settling;
    xterm.onSelectionChange(() => {
      clearTimeout(settling);
      if (!view.terminal.copy_on_select || !xterm.hasSelection()) return;
      settling = setTimeout(() => xterm.hasSelection() && navigator.clipboard.writeText(xterm.getSelection()).catch(() => {}), 150);
    });
    xterm.onData((data) => {
      if (term.ended) return;
      // Typed, or answered by xterm itself, before the shell's number is known.
      if (term.id === null) term.early.push(data);
      else invoke("term_write", { id: term.id, data }).catch(() => {});
    });
    xterm.onResize(({ cols, rows }) => term.id !== null && invoke("term_resize", { id: term.id, cols, rows }));
    term.watch = new ResizeObserver(() => term === current() && fit());
    term.watch.observe(host);
    terms.push(term);
    localStorage.setItem("terms-hidden", "0");
    if (!work.isOpen()) work.toggle(true);
    show(terms.length - 1);
    // Once it has its place and so its size.
    await new Promise((done) => requestAnimationFrame(done));
    fit();
    try {
      const id = await invoke("term_open", { project, path, cols: xterm.cols, rows: xterm.rows });
      // What it printed before its number was known here.
      for (const [from, data] of waiting.splice(0)) if (from === id) xterm.write(bytes(data));
      term.id = id;
      for (const data of term.early.splice(0)) invoke("term_write", { id, data }).catch(() => {});
    } catch (e) {
      problem = String(e);
      close(terms.indexOf(term));
    }
  };

  // Printed by a shell whose number is not known here yet: it starts printing at once.
  const waiting = [];

  function paint() {
    const strip = tabStrip(
      terms.map((term, i) => ({
        name: term.name,
        title: term.ended ? `${term.name} · ended` : term.name,
        on: i === at,
        classes: [term.ended && "ended"],
        face: symbol("lucide/square-terminal"),
      })),
      { show, close, shut: "Close, and stop what runs in it" },
    );
    const said = make("span", "said warn");
    said.textContent = problem;
    const more = make("button", "square", symbol("plus"));
    more.onclick = fresh;
    more.title = "New terminal in a project's folder";
    bar.replaceChildren(strip, make("div", "tools", said, more));
  }

  // Hidden by their button: they keep running.
  const hidden = () => localStorage.getItem("terms-hidden") === "1";
  const shown = () => terms.length > 0 && !hidden();

  // In the editor's pane only while the settings put it there.
  work.parts.push(() => shown() && view.layout.terminal === "right");

  /// Open one in the project's folder, asking which project when there are several.
  function fresh(e) {
    if (view.projects.length === 1) return work.openTerminal(0, "");
    e.stopPropagation();
    popup(e, view.projects.map((p, i) => [p.name, () => work.openTerminal(i, ""), false, "folder-code"]));
  }

  // The button at the top: opens one when there is none, else shows or hides them.
  work.termButton.onclick = (e) => {
    if (!terms.length) return fresh(e);
    const reveal = !work.isOpen() || hidden();
    localStorage.setItem("terms-hidden", reveal ? "0" : "1");
    if (!work.isOpen()) work.toggle(true);
    if (reveal) show(at);
    else work.place();
  };

  work.placed.push((open) => {
    // Under the editor, under the transcript, or under both.
    const at = view.layout.terminal;
    const slot = $({ right: "work-main", bottom: "term-bottom", wide: "term-wide" }[at]);
    if (pane.parentElement !== slot) slot.append(pane);
    pane.hidden = !shown();
    work.termButton.classList.toggle("on", open && shown());
    $("term-bottom").hidden = !(open && at === "bottom" && shown());
    $("term-wide").hidden = !(open && at === "wide" && shown());
    // Under the editor it has the height it was dragged to; alone it has the pane.
    const alone = at === "right" && $("editor").hidden;
    pane.classList.toggle("alone", alone);
    pane.style.height = alone ? "" : `${Number(localStorage.getItem("terms-height")) || 260}px`;
    requestAnimationFrame(fit);
  });

  dragged(grip, (e) => {
    const [from, was] = [e.clientY, pane.getBoundingClientRect().height];
    return (m) => {
      // Its slot under the transcript is only as high as it is itself: the room is the stage's.
      const most = view.layout.terminal === "right" ? pane.parentElement.clientHeight - 80 : $("stage").clientHeight * 0.65;
      localStorage.setItem("terms-height", Math.round(Math.min(Math.max(was + from - m.clientY, 80), Math.max(most, 80))));
      work.place();
    };
  });

  grip.ondblclick = () => {
    localStorage.removeItem("terms-height");
    work.place();
  };

  // Another conversation: its terminals are closed, if the settings say so. Kept ones stay
  // in their tabs, and show again with the workspace.
  work.resets.push(() => {
    if (view.terminal.close_on_switch) while (terms.length) close(terms.length - 1);
  });

  // Turned off: they end.
  work.states.push(() => {
    if (!pluginOn("terminal")) while (terms.length) close(terms.length - 1);
  });

  listen("term", (e) => {
    const [id, data] = e.payload;
    const term = terms.find((term) => term.id === id);
    if (term) term.xterm.write(bytes(data));
    else if (terms.some((term) => term.id === null)) waiting.push([id, data]);
  });

  listen("term-exit", (e) => {
    const term = terms.find((term) => term.id === e.payload);
    if (!term) return;
    term.ended = true;
    term.xterm.write("\r\n\x1b[90m[ended]\x1b[0m");
    paint();
  });

  paint();
})();
