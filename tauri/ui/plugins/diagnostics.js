// The Diagnostics plugin's part of the page: a Problems panel, marks on files with problems in
// the tree, and the problems in the editor. A check runs the project's own code (build scripts,
// macros, linter configs), so it starts only from the user: a save in the editor, or Check.
// Messages and names reach the page only as `textContent` or in the editor's tooltips.

(() => {
  const work = window.work;
  const { make, symbol, leaf } = work;
  const ID = "diagnostics";
  const on = () => !!view?.plugins.includes(ID);
  const ask = (name, args) => invoke("plugin", { id: ID, name, args });
  const parent = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
  /// The most problems listed under a project; the rest are counted.
  const MOST = 500;
  const ICONS = { error: "lucide/circle-x", warning: "lucide/circle-exclamation-point", info: "lucide/info" };

  // Each project's last report by its index, a check under way, one asked for meanwhile, what
  // went wrong asking, and saves waiting to be checked.
  const reports = new Map();
  const running = new Set();
  const again = new Set();
  const failed = new Map();
  const waiting = new Map();
  // Counts the conversations and project lists: an answer for an earlier one is dropped.
  let era = 0;
  let wasOn = false;
  // How many projects there were: one added to a conversation makes no reset.
  let shelves = 0;

  const panel = make("div");
  panel.id = "problems";

  const count = (problems, severity) => problems.filter((p) => p.severity === severity).length;
  const worst = (problems) => ["error", "warning"].find((s) => problems.some((p) => p.severity === s)) ?? null;
  const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

  work.marks.push((project, path, dir) => {
    const report = on() && reports.get(project);
    if (!report) return null;
    const inside = path ? `${path}/` : "";
    const mine = report.problems.filter((p) => (dir ? p.path.startsWith(inside) : p.path === path));
    const kind = worst(mine);
    if (!kind) return null;
    const [errors, warnings] = [count(mine, "error"), count(mine, "warning")];
    const title = [errors && plural(errors, "error"), warnings && plural(warnings, "warning")].filter(Boolean).join(", ");
    if (dir) return { className: `diag-dir-${kind}`, letter: "•", title };
    return { className: `diag-${kind}`, letter: String(errors || warnings), title };
  });

  work.lints.push((project, path) => {
    if (!on()) return [];
    const problems = reports.get(project)?.problems.filter((p) => p.path === path) ?? [];
    return problems.map((p) => ({ ...p, message: p.code ? `${p.message} [${p.code}]` : p.message }));
  });

  // A save checks its project, once the saves have settled.
  work.saved.push((project) => {
    if (!on() || !view.diagnostics?.on_save) return;
    clearTimeout(waiting.get(project));
    waiting.set(
      project,
      setTimeout(() => {
        waiting.delete(project);
        check(project);
      }, 800),
    );
  });

  /// Draw what is known everywhere it shows.
  function shown() {
    work.repaint();
    work.relint?.();
    paint();
  }

  /// Check a project. One saved during a check is checked again after it.
  async function check(project) {
    if (!on()) return;
    if (running.has(project)) return again.add(project);
    const asked = era;
    running.add(project);
    failed.delete(project);
    paint();
    try {
      const report = await ask("check", { project });
      if (asked === era) reports.set(project, report);
    } catch (e) {
      if (asked === era) failed.set(project, String(e));
    } finally {
      if (asked === era) {
        running.delete(project);
        shown();
        if (again.delete(project)) check(project);
      }
    }
  }

  /// What the last checks found, from before the window opened or the plugin was turned on.
  async function load() {
    if (!on() || !view) return;
    const asked = era;
    await Promise.all(
      view.projects.map(async (_, project) => {
        try {
          const report = await ask("report", { project });
          if (report && asked === era && !reports.has(project)) reports.set(project, report);
        } catch {}
      }),
    );
    if (asked === era) shown();
  }

  const square = (face, title, run, disabled = false) => {
    const button = make("button", "square plain", symbol(face));
    button.title = title;
    button.disabled = disabled;
    button.onclick = (e) => {
      e.stopPropagation();
      run();
    };
    return button;
  };

  const when = (at) => {
    const seconds = Math.max(0, Date.now() / 1000 - at);
    if (seconds < 60) return "just now";
    if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
    return new Date(at * 1000).toLocaleString();
  };

  function note(text, bad) {
    const line = make("p", bad ? "problem" : "said");
    line.textContent = text;
    return line;
  }

  function problemRow(project, p) {
    const text = make("span", "entry");
    text.textContent = p.message.split("\n")[0];
    const at = make("span", "where");
    at.textContent = `${p.line}:${p.col}`;
    const line = make("div", `node problem diag-${p.severity}`, symbol(ICONS[p.severity] ?? ICONS.info), text, at);
    line.title = `${p.source}${p.code ? ` ${p.code}` : ""}: ${p.message}`;
    line.tabIndex = 0;
    const open = () => work.openFile?.(project, p.path, p.line, p.col);
    line.onclick = open;
    line.onkeydown = (e) => e.key === "Enter" && open();
    return line;
  }

  function paint() {
    if (!on() || !view) return panel.replaceChildren();
    const out = [];
    view.projects.forEach((shelf, project) => {
      const report = reports.get(project);
      const problems = report?.problems ?? [];
      const busy = running.has(project);
      const name = make("span", "entry");
      name.textContent = shelf.name;
      const counts = make("span", "counts");
      if (report) {
        counts.textContent = `${count(problems, "error")} ✕ · ${count(problems, "warning")} !`;
        const by = report.ran.map((r) => r.name).join(", ") || "nothing";
        counts.title = `Checked ${when(report.at)} by ${by}`;
      }
      const go = square(busy ? "lucide/loader-circle" : "lucide/play", busy ? "Checking…" : "Check now", () => check(project), busy);
      out.push(make("div", "node project", symbol("folder-code"), name, counts, go));
      if (failed.has(project)) out.push(note(failed.get(project), true));
      for (const ran of report?.ran ?? []) if (ran.failed) out.push(note(`${ran.name}: ${ran.failed}`, true));
      if (busy) out.push(note("Checking…", false));
      else if (!report && !failed.has(project)) out.push(note("Not checked yet. Saving a file checks it, or press Check.", false));
      else if (report && !report.ran.length) out.push(note("Nothing here to check with: no Cargo.toml, tsconfig.json, eslint or ruff config.", false));
      else if (report && !problems.length) out.push(note("No problems", false));

      const files = new Map();
      for (const p of problems.slice(0, MOST)) {
        if (!files.has(p.path)) files.set(p.path, []);
        files.get(p.path).push(p);
      }
      for (const [path, list] of files) {
        const file = make("span", "entry");
        file.textContent = leaf(path);
        const where = make("span", "where");
        where.textContent = parent(path);
        const many = make("span", `mark diag-${worst(list) ?? "info"}`);
        many.textContent = String(list.length);
        const head = make("div", "node file", symbol("lucide/file"), file, where, many);
        head.title = path;
        head.tabIndex = 0;
        const open = () => work.openFile?.(project, path);
        head.onclick = open;
        head.onkeydown = (e) => e.key === "Enter" && open();
        out.push(head, ...list.map((p) => problemRow(project, p)));
      }
      if (problems.length > MOST) out.push(note(`${problems.length - MOST} more not listed`, false));
    });
    const at = panel.scrollTop;
    panel.replaceChildren(...out);
    panel.scrollTop = at;
  }

  work.panels.push({ id: "problems", name: "Problems", icon: "lucide/circle-exclamation-point", element: panel, on });

  work.states.push(() => {
    const now = on();
    if (now && (!wasOn || view.projects.length !== shelves)) {
      paint();
      load();
    }
    shelves = view.projects.length;
    if (!now && wasOn) {
      reports.clear();
      shown();
    }
    wasOn = now;
  });

  // Another conversation, or other projects: what was known is of other folders.
  work.resets.push(() => {
    era++;
    for (const timer of waiting.values()) clearTimeout(timer);
    for (const kept of [reports, running, again, failed, waiting]) kept.clear();
    paint();
    load();
  });
})();
