// The Git plugin's part of the page: marks on changed files in the tree, and a Changes panel
// beside it to see diffs, stage, commit, push and sync. Everything goes through the app's `plugin`
// command, named by project index and a path inside the project. Names and diffs reach the
// page only as `textContent` or in the editor.

(() => {
  const work = window.work;
  const { make, symbol, leaf } = work;
  const ID = "git";
  const on = () => !!view?.plugins.includes(ID);
  const git = (name, args) => invoke("plugin", { id: ID, name, args });
  const parent = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");

  // Each project's status by its index, a message being written for each, and a line to show.
  const statuses = new Map();
  const messages = new Map();
  const notes = new Map();
  // Diffs open in the editor, by their tab's key: what to ask for to show them again.
  const diffs = new Map();
  // A push or commit under way, by project.
  const busy = new Set();
  let wasOn = false;
  // How many projects there were: one added to a conversation makes no reset.
  let shelves = 0;

  const panel = make("div");
  panel.id = "changes";

  /// What a file's letters come to: one letter, a class for its colour, and words.
  function kind(file) {
    const both = file.staged + file.unstaged;
    if (both.includes("U") || both === "AA" || both === "DD") return ["!", "git-conflict", "Conflict"];
    if (file.staged === "?") return ["U", "git-untracked", "Untracked"];
    const letter = file.unstaged !== "." ? file.unstaged : file.staged;
    const words = { M: "Changed", A: "Added", D: "Deleted", R: "Renamed", C: "Copied", T: "Type changed" };
    const colour = { A: "git-added", D: "git-deleted", R: "git-added", C: "git-added" };
    return [letter, colour[letter] ?? "git-modified", words[letter] ?? "Changed"];
  }

  work.marks.push((project, path, dir) => {
    const status = on() && statuses.get(project);
    if (!status?.repo) return null;
    if (!dir) {
      const file = status.files.find((f) => f.path === path);
      if (!file) return null;
      const [letter, className, title] = kind(file);
      return { className, letter, title: `${title}${file.staged !== "." && file.staged !== "?" ? ", staged" : ""}` };
    }
    const inside = path ? `${path}/` : "";
    if (!status.files.some((f) => f.path.startsWith(inside))) return null;
    return { className: "git-folder", letter: "•", title: path ? "Holds changes" : `On ${status.branch ?? "a detached HEAD"}` };
  });

  /// Ask for every project's status again, and the diffs that are open.
  async function refresh() {
    if (!on() || !view) return;
    const count = view.projects.length;
    await Promise.all(
      view.projects.map(async (_, project) => {
        try {
          statuses.set(project, await git("status", { project }));
        } catch (e) {
          statuses.set(project, { repo: false, files: [] });
          notes.set(project, [String(e), true]);
        }
      }),
    );
    // Another conversation came meanwhile.
    if (view.projects.length !== count) return;
    for (const [key, asked] of diffs) {
      if (!work.textOpen(key)) diffs.delete(key);
      else show(asked, false);
    }
    work.repaint();
    paint();
  }

  let timer = null;
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(refresh, 300);
  };

  /// Open a file's diff in the editor, or bring it up to date there.
  async function show(asked, focus = true) {
    const { project, path, staged, untracked } = asked;
    const key = `git:${project}:${staged ? "staged" : "work"}:${path}`;
    try {
      const text = await git("diff", { project, path, staged, untracked });
      diffs.set(key, asked);
      work.openDiff(key, project, `${path} · ${staged ? "staged" : "diff"}`, text, path, focus);
    } catch (e) {
      if (focus) say(project, String(e), true);
    }
  }

  /// A line under a project's message box: what a command said, or `bad`, what went wrong.
  function say(project, text, bad = false) {
    notes.set(project, [text, bad]);
    paint();
  }

  /// Run a command for a project, then look again. True if it went.
  async function act(project, name, args = {}) {
    notes.delete(project);
    busy.add(project);
    paint();
    try {
      const said = await git(name, { project, ...args });
      if (typeof said === "string" && said.trim()) notes.set(project, [said.trim(), false]);
      return true;
    } catch (e) {
      notes.set(project, [String(e), true]);
      return false;
    } finally {
      busy.delete(project);
      await refresh();
    }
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

  function row(project, file, staged) {
    const [letter, className, title] = kind(file);
    const name = make("span", "entry");
    name.textContent = leaf(file.path);
    const where = make("span", "where");
    where.textContent = parent(file.path);
    const mark = make("span", "mark");
    mark.textContent = staged && file.staged !== "?" ? file.staged : letter;
    const line = make("div", `node ${className}`, name, where);
    line.title = `${file.path}${file.from ? ` (was ${file.from})` : ""} · ${title}`;
    line.tabIndex = 0;
    const untracked = file.staged === "?";
    const open = () => show({ project, path: file.path, staged, untracked });
    line.onclick = open;
    line.onkeydown = (e) => e.key === "Enter" && open();
    const gone = (staged ? file.staged : file.unstaged) === "D";
    line.append(
      square("lucide/file-pen", "Open the file", () => work.openFile?.(project, file.path), gone),
      staged
        ? square("lucide/minus", "Unstage", () => act(project, "unstage", { paths: [file.path] }))
        : square("lucide/plus", "Stage", () => act(project, "stage", { paths: [file.path] })),
      mark,
    );
    return line;
  }

  function group(project, title, files, staged) {
    if (!files.length) return [];
    const label = make("span", "entry");
    label.textContent = `${title} (${files.length})`;
    const all = staged
      ? square("lucide/minus", "Unstage all", () => act(project, "unstage", { paths: files.map((f) => f.path) }))
      : square("lucide/plus", "Stage all", () => act(project, "stage", { paths: files.map((f) => f.path) }));
    return [make("div", "group", label, all), ...files.map((file) => row(project, file, staged))];
  }

  function messageBox(project) {
    if (!messages.has(project)) {
      const box = make("textarea", "message");
      box.placeholder = "Commit message";
      box.rows = 2;
      box.spellcheck = true;
      box.oninput = () => {
        const go = box.parentElement?.querySelector(".commit");
        if (go) go.disabled = !committable(project);
      };
      box.onkeydown = (e) => {
        e.stopPropagation();
        if (e.key === "Enter" && e.ctrlKey) commit(project);
      };
      messages.set(project, box);
    }
    return messages.get(project);
  }

  const isStaged = (file) => file.staged !== "." && file.staged !== "?";
  const committable = (project) =>
    !busy.has(project) && !!statuses.get(project)?.files.some(isStaged) && !!messageBox(project).value.trim();

  async function commit(project) {
    const box = messageBox(project);
    if (!committable(project)) return;
    if (await act(project, "commit", { message: box.value })) {
      box.value = "";
      if (!notes.has(project)) say(project, "Committed");
    }
  }

  /// How a branch stands against its upstream, as of the last fetch, in words.
  function against({ branch, upstream, gone, ahead, behind }) {
    if (!branch) return "No branch is checked out";
    if (!upstream) return "Tracks no branch on a remote";
    if (gone) return `${upstream} is not there`;
    if (!ahead && !behind) return `Up to date with ${upstream}, as last fetched`;
    return `${[ahead && `${ahead} to push`, behind && `${behind} to pull`].filter(Boolean).join(", ")} (${upstream})`;
  }

  function paint() {
    if (!on() || !view) return panel.replaceChildren();
    const out = [];
    view.projects.forEach((shelf, project) => {
      const status = statuses.get(project);
      const name = make("span", "entry");
      name.textContent = shelf.name;
      const head = make("div", "node project", symbol("folder-code"), name);
      out.push(head);
      if (!status) return;
      if (!status.repo) {
        const not = make("p", "weak");
        not.textContent = "Not in a git repository";
        out.push(not);
        return;
      }
      const branch = make("span", "branch");
      branch.textContent = status.branch ?? "detached";
      branch.title = status.upstream ? `Tracks ${status.upstream}` : "Tracks no branch";
      const counts = make("span", "counts");
      counts.textContent = status.upstream && !status.gone ? `↑${status.ahead} ↓${status.behind}` : "";
      counts.title = status.upstream ? `${status.ahead} to push, ${status.behind} to pull` : "";
      const working = busy.has(project);
      head.append(
        branch,
        counts,
        square("lucide/refresh-cw", "Look again at the files", refresh),
        square("lucide/cloud-upload", "Push", () => act(project, "push"), working || !status.upstream || !status.ahead),
      );
      const staged = status.files.filter(isStaged);
      const changed = status.files.filter((f) => f.unstaged !== "." || f.staged === "?");
      const box = messageBox(project);
      const go = make("button", "commit", symbol("lucide/check"), working ? "Working…" : "Commit");
      go.disabled = !committable(project);
      go.title = staged.length ? "Commit what is staged · Ctrl+Enter" : "Stage something to commit first";
      go.onclick = () => commit(project);
      const sync = make("button", "commit", symbol("lucide/cloud-sync"), "Sync");
      sync.disabled = working || !status.upstream;
      sync.title = status.upstream
        ? `Fetch, then pull from or push to ${status.upstream}`
        : "This branch tracks no branch to sync with";
      sync.onclick = () => act(project, "sync");
      out.push(make("div", "compose", box, make("div", "actions", go, sync)));
      const standing = make("p", "weak");
      standing.textContent = `${status.files.length ? "" : "Nothing to commit. "}${against(status)}`;
      out.push(standing);
      if (notes.has(project)) {
        const [text, bad] = notes.get(project);
        const note = make("p", bad ? "problem" : "said");
        note.textContent = text;
        out.push(note);
      }
      out.push(...group(project, "Staged", staged, true), ...group(project, "Changes", changed, false));
    });
    // Typing goes on where it was.
    const typing = document.activeElement?.classList?.contains("message") ? document.activeElement : null;
    const [from, to] = [typing?.selectionStart, typing?.selectionEnd];
    const at = panel.scrollTop;
    panel.replaceChildren(...out);
    panel.scrollTop = at;
    if (typing && panel.contains(typing)) {
      typing.focus();
      typing.setSelectionRange(from, to);
    }
  }

  work.panels.push({ id: "changes", name: "Changes", icon: "lucide/git-branch", element: panel, on });

  work.states.push(() => {
    const now = on();
    if (now && (!wasOn || view.projects.length !== shelves)) {
      paint();
      refresh();
    }
    shelves = view.projects.length;
    if (!now && wasOn) {
      statuses.clear();
      work.repaint();
    }
    wasOn = now;
    // Diffs are drawn again in a new style; the fetch follows its setting.
    const style = view.git.diff;
    if (style !== drawnAs) for (const asked of diffs.values()) show(asked, false);
    drawnAs = style;
    fetching(now ? view.git.fetch_mins : 0);
  });

  // Fetch from the remotes of the projects on screen every so many minutes (`fetch_mins`, 0
  // never). Those with no upstream branch are left alone. A failure is said under the project;
  // the watch on `.git` brings the new state in.
  let drawnAs = null;
  let every = 0;
  let fetcher = null;
  function fetching(minutes) {
    if (minutes === every) return;
    every = minutes;
    clearInterval(fetcher);
    fetcher = minutes ? setInterval(fetchAll, minutes * 60_000) : null;
  }
  async function fetchAll() {
    if (!on() || !view) return;
    const count = view.projects.length;
    await Promise.all(
      view.projects.map(async (_, project) => {
        if (!statuses.get(project)?.upstream || busy.has(project)) return;
        try {
          await git("fetch", { project });
          if (notes.get(project)?.[2]) notes.delete(project);
        } catch (e) {
          if (view.projects.length === count) notes.set(project, [`Fetch: ${e}`, true, "fetch"]);
        }
      }),
    );
    paint();
  }

  // Another conversation, or other projects: what was known is of other folders.
  work.resets.push(() => {
    statuses.clear();
    messages.clear();
    notes.clear();
    diffs.clear();
    paint();
    soon();
  });

  // Files changed, or the repository moved on (`.git`, from a commit in a terminal, say).
  listen("files", () => on() && soon());
})();
