// The workspace: the files of the conversation's projects as a tree, where its parts sit in
// the window, and what the editor (`editor.js`) and the terminals (`terminal.js`) share. A
// file is named by its project's place in the list and its path inside it, never by a path of
// the disk. Names reach the page as `textContent` only.

(() => {
  const join = (dir, name) => (dir ? `${dir}/${name}` : name);
  const key = (project, path) => `${project}:${path}`;

  // A file's icon and tint in the tree, by its whole name, then by its extension.
  const KINDS = [
    ["file-code", "#e8a33d", "rs"],
    ["file-code", "#e6c84f", "js mjs cjs jsx"],
    ["file-code", "#4f9be6", "ts mts cts tsx"],
    ["file-code", "#5aa0d0", "py pyi"],
    ["file-code", "#6fc7d9", "go"],
    ["file-code", "#b07ae8", "kt kts java scala groovy gradle"],
    ["file-code", "#8f93e6", "php"],
    ["file-code", "#5c8fd6", "c h cpp cc cxx hpp hh cs"],
    ["file-code", "#e07a5f", "swift rb"],
    ["file-code", "#e36d4f", "html htm xml svelte vue"],
    ["file-code", "#5a9be6", "css scss sass less"],
    ["file-terminal", "#8fcf6a", "sh bash zsh fish ps1 psm1 bat cmd"],
    ["file-braces", "#d9c04a", "json jsonc json5"],
    ["file-cog", "#a0a0a0", "toml yaml yml ini cfg conf env editorconfig lock"],
    ["file-text", "#6fb3e0", "md markdown mdx rst"],
    ["file-text", "#b0b0b0", "txt log"],
    ["file-spreadsheet", "#5fbf7f", "csv tsv xlsx xls ods"],
    ["file-database", "#d08fd0", "sql sqlite db"],
    ["file-image", "#c88ee6", "png jpg jpeg gif webp bmp ico svg avif tiff"],
    ["file-music", "#e68fb0", "wav mp3 flac ogg opus m4a"],
    ["file-video-camera", "#e68f8f", "mp4 mkv webm mov avi"],
    ["file-archive", "#c9a26b", "zip 7z tar gz tgz xz bz2 rar zst"],
    ["file-type", "#b0b0b0", "pdf ttf otf woff woff2"],
    ["file-key", "#e0b050", "pem key crt cer pub"],
    ["file-cog", "#e0884f", "exe dll so dylib bin wasm"],
  ];
  const NAMES = {
    dockerfile: ["file-box", "#4f9be6"],
    makefile: ["file-terminal", "#8fcf6a"],
    license: ["file-badge", "#d9c04a"],
    "license.md": ["file-badge", "#d9c04a"],
    ".gitignore": ["file-cog", "#e8664f"],
    ".gitattributes": ["file-cog", "#e8664f"],
    ".gitmodules": ["file-cog", "#e8664f"],
    "cargo.toml": ["file-box", "#e8a33d"],
    "package.json": ["file-box", "#8fcf6a"],
  };
  const BY_EXT = new Map(KINDS.flatMap(([name, tint, exts]) => exts.split(" ").map((e) => [e, [name, tint]])));
  const kindOf = (file) => {
    const lower = file.toLowerCase();
    const dot = lower.lastIndexOf(".");
    return NAMES[lower] ?? (dot >= 0 ? BY_EXT.get(lower.slice(dot + 1)) : null) ?? ["file", null];
  };

  // The least the transcript keeps of the window's width, as in style.css.
  const TALK_MIN = 340;
  // How wide the tree right of the transcript may be dragged, and the editor beside it.
  const TREE = [140, 1200, 200];
  // The least height of the conversations and of the tree under them, as in style.css.
  const STACK_MIN = 80;
  const MAIN_MIN = 200;
  const treeWidth = () => Number(localStorage.getItem("tree-width")) || TREE[2];

  // The buttons at the right of the conversation's top line: the tree, the terminals.
  const square = (name, title) => {
    const button = make("button", "square plain", symbol(name));
    button.title = title;
    return button;
  };
  const treeButton = square("lucide/folder-tree", "Show or hide the files · Ctrl+B");
  const termButton = square("lucide/square-terminal", "Show or hide the terminals, or open one");
  treeButton.id = "show-tree";
  termButton.id = "show-terms";

  const tree = make("div");
  tree.id = "tree";
  // The tree's place: tabs over it when a plugin has a panel (Files, Changes), then the tree or
  // the panel picked.
  const head = make("div");
  head.id = "side-tabs";
  const side = make("div", "", head, tree);
  side.id = "side";
  // The folders that are open, and what is in each folder that was listed.
  const opened = new Set();
  const kids = new Map();
  // A name being typed: for a new file or folder in `dir`, or for `was` when renaming.
  let naming = null;
  let picked = "";
  let note = "";
  // What the tree was last drawn for: the conversation and its projects.
  let shownFor = null;
  // The settings of the tree it was last drawn with.
  let lookedLike = "";

  const work = (window.work = {
    /// Each is told when the conversation or its projects change: what was open is gone.
    resets: [],
    /// Each is told the folders something changed in on disk: `[project, folder]` pairs.
    changes: [],
    /// Each says whether it has something to show in the pane beside the transcript.
    parts: [],
    /// Open a file in the editor, or a terminal in a folder: set by `editor.js`, `terminal.js`.
    openFile: null,
    openTerminal: null,
    /// A file or folder was renamed or deleted in the tree.
    moved: [],
    gone: [],
    /// Each is told every new state, after the tree: how plugins see what is on.
    states: [],
    /// Panels of the plugins that are on, shown in place of the tree from the tabs over it:
    /// `{ id, name, icon, element, on() }`.
    panels: [],
    /// Each says how a file or folder of the tree is marked: `(project, path, dir)` gives
    /// `{ className, letter, title }` or nothing.
    marks: [],
    /// Each is told a file was saved in the editor: `(project, path)`.
    saved: [],
    /// Each gives the problems in a file to mark in the editor: `(project, path)` gives
    /// `[{ line, col, end_line, end_col, severity, message, source }]`, counted from 1.
    lints: [],
    /// Each draws a kind of file as it reads, beside its text or in its place:
    /// `{ id, on(), takes(language), draw(box, { project, path, text }) }`.
    previews: [],
    /// Draw the preview on show again, as when a picture in it changed: set by `editor.js`.
    repreview: null,
    /// Put the `lints` in the open files again: set by `editor.js`.
    relint: null,
    /// A row of the tree as drawn, which does nothing: for the sample in the settings.
    row: drawRow,
    /// Draw the tree again, as when a plugin's marks changed.
    repaint: () => paint(),
    /// Show the tree (`files`) or a plugin's panel by its id.
    showSide(id) {
      localStorage.setItem("side-tab", id);
      if (!work.treeShown()) work.toggleTree();
      sideTabs();
    },
    isOpen: () => pluginOn("workspace") && localStorage.getItem("work-open") === "1" && !!view?.projects.length,
    /// The tree is shown while the workspace is open, unless its button hid it.
    treeShown: () => work.isOpen() && localStorage.getItem("tree-hidden") !== "1",
    /// The whole workspace (Ctrl+B): opened, it shows the tree again.
    toggle(open = !work.isOpen()) {
      if (!pluginOn("workspace")) return;
      localStorage.setItem("work-open", open ? "1" : "0");
      if (open) localStorage.setItem("tree-hidden", "0");
      // The tree in the list is no use while the list is folded.
      if (open && view.layout.tree === "left") localStorage.setItem("list-folded", "0");
      listShape();
      work.place();
    },
    /// The tree alone; the editor and the terminals stay as they are.
    toggleTree() {
      if (!work.isOpen()) return work.toggle(true);
      const show = !work.treeShown();
      localStorage.setItem("tree-hidden", show ? "0" : "1");
      if (show && view.layout.tree === "left") localStorage.setItem("list-folded", "0");
      listShape();
      work.place();
    },
    /// The top line's buttons, while the conversation has projects to work on.
    buttons: () => {
      if (!view?.projects.length || !pluginOn("workspace")) return [];
      return [make("span", "work-buttons", treeButton, ...(pluginOn("terminal") ? [termButton] : []))];
    },
    termButton,
    /// Put each part where the settings say, and show the pane if it holds anything.
    place() {
      if (!view) return;
      const open = work.isOpen();
      const shown = work.treeShown();
      const left = view.layout.tree === "left";
      const slot = $(left ? "tree-left" : "tree-right");
      if (side.parentElement !== slot) slot.append(side);
      // Under the conversations: as high as it was dragged, else half.
      const high = Number(localStorage.getItem("tree-height"));
      $("tree-left").style.flex = high ? `0 1 ${high}px` : "";
      $("tree-left").hidden = !(shown && left);
      $("tree-right").hidden = left || !shown;
      // The pane's side, and the tree's within it: beside the transcript or at the far side.
      const pane = $("work").classList;
      pane.toggle("left", view.layout.editor === "left");
      pane.toggle("turned", (view.layout.editor === "left") !== (view.layout.tree === "edge"));
      treeButton.classList.toggle("on", shown);
      const busy = work.parts.some((part) => part());
      const right = shown && !left;
      $("work-main").hidden = !busy;
      $("work").hidden = !(open && (right || busy));
      $("work").classList.toggle("wide", busy);
      $("tree-grip").hidden = !(right && busy);
      // As wide as each was dragged, as far as the transcript keeps room to be read.
      const middle = $("middle").clientWidth;
      // Less the pane's own edge.
      const room = middle - $("history").offsetWidth - $("board").offsetWidth - TALK_MIN - 1;
      const treeWide = right ? Math.max(Math.min(treeWidth(), TREE[1], room - (busy ? MAIN_MIN : 0)), TREE[0]) : 0;
      $("tree-right").style.width = `${treeWide}px`;
      const want = Number(localStorage.getItem("work-width")) || 520;
      $("work-main").style.width = `${Math.max(Math.min(want, room - treeWide), MAIN_MIN)}px`;
      for (const placed of work.placed) placed(open);
    },
    /// Each is told when the parts were placed, with whether the workspace is open.
    placed: [],
    /// Called with each new state: another conversation or other projects start the tree afresh.
    seen() {
      const now = { on: pluginOn("workspace"), current: view.current, projects: view.projects.map((p) => `${p.name}\n${p.path}`) };
      const was = shownFor;
      shownFor = now;
      // A project added at the end leaves the others where they were. Turned off, everything closes.
      const kept = was && was.on === now.on && was.current === now.current && was.projects.every((p, i) => p === now.projects[i]);
      if (!kept) {
        opened.clear();
        kids.clear();
        naming = null;
        note = "";
        for (const reset of work.resets) reset();
      }
      const look = JSON.stringify(view.files);
      if (!kept || was.projects.length !== now.projects.length || look !== lookedLike) {
        lookedLike = look;
        tree.dataset.rows = view.files.rows;
        // A project's own folder starts open, if the settings say so.
        if (work.isOpen() && view.files.open_projects && (!kept || was.projects.length !== now.projects.length)) now.projects.forEach((_, i) => !opened.has(key(i, "")) && toggle(i, ""));
        paint();
      }
      for (const told of work.states) told();
      sideTabs();
      work.place();
    },
  });

  /// The tabs over the tree, for the plugins' panels that are on, and the one picked shown.
  function sideTabs() {
    const panels = work.panels.filter((panel) => panel.on());
    let picked = localStorage.getItem("side-tab") ?? "files";
    if (!panels.some((panel) => panel.id === picked)) picked = "files";
    const tab = (id, name, face) => {
      const button = make("button", id === picked ? "on" : "", symbol(face), name);
      button.title = name;
      button.onclick = () => work.showSide(id);
      return button;
    };
    head.hidden = !panels.length;
    head.replaceChildren(tab("files", "Files", "lucide/folder-tree"), ...panels.map((p) => tab(p.id, p.name, p.icon)));
    tree.hidden = picked !== "files";
    for (const panel of work.panels) {
      if (panel.element.parentElement !== side) side.append(panel.element);
      panel.element.hidden = panel.id !== picked;
    }
  }

  async function load(project, path) {
    try {
      kids.set(key(project, path), await invoke("ws_list", { project, path }));
    } catch (e) {
      // The folder is gone, or may not be listed.
      kids.delete(key(project, path));
      opened.delete(key(project, path));
      if (path) note = String(e);
    }
    paint();
  }

  function toggle(project, path) {
    const at = key(project, path);
    if (opened.has(at)) opened.delete(at);
    else {
      opened.add(at);
      load(project, path);
    }
    paint();
  }

  /// Do something to a file and say why if it could not be done. The tree hears of the change
  /// from the watch on the folder; the folder is listed again here too, in case it does not.
  async function act(command, args, dir) {
    note = "";
    try {
      await invoke(command, args);
    } catch (e) {
      note = String(e);
    }
    if (kids.has(key(args.project, dir))) await load(args.project, dir);
    else paint();
    return !note;
  }

  /// The box a name is typed into. Enter or a click elsewhere keeps it, Esc does not.
  function nameBox(depth) {
    const { project, dir, kind, was } = naming;
    const box = make("input", "naming");
    box.value = was ?? "";
    box.spellcheck = false;
    box.maxLength = 200;
    box.placeholder = kind === "folder" ? "Folder name" : "File name";
    let over = false;
    const done = async (keep) => {
      if (over) return;
      over = true;
      naming = null;
      const name = box.value.trim();
      if (!keep || !name || name === was) return paint();
      const path = join(dir, name);
      if (kind !== "rename") {
        const made = await act("ws_create", { project, path, dir: kind === "folder" }, dir);
        if (made && kind === "file") work.openFile?.(project, path);
        return;
      }
      const from = join(dir, was);
      if (await act("ws_rename", { project, path: from, to: path }, dir)) {
        for (const moved of work.moved) moved(project, from, path);
      }
    };
    box.onclick = (e) => e.stopPropagation();
    box.onblur = () => done(true);
    box.onkeydown = (e) => {
      e.stopPropagation();
      if (e.key === "Enter") done(true);
      if (e.key === "Escape") done(false);
    };
    const row = make("div", "node", symbol(kind === "folder" ? "lucide/folder" : "lucide/file"), box);
    row.style.paddingLeft = `${22 + depth * 14}px`;
    // Once it is in the page: the name without its ending is selected, ready to be typed over.
    requestAnimationFrame(() => {
      box.focus();
      const dot = box.value.lastIndexOf(".");
      box.setSelectionRange(0, dot > 0 ? dot : box.value.length);
    });
    return row;
  }

  function begin(project, dir, kind, was) {
    naming = { project, dir, kind, was };
    if (kind !== "rename" && !opened.has(key(project, dir))) return toggle(project, dir);
    paint();
  }

  function remove(project, path, dir) {
    askDelete(`Move ${leaf(path)}${dir ? " and all that is in it" : ""} to the ${BIN}?`, async () => {
      if (await act("ws_delete", { project, path }, folderOf(path))) for (const gone of work.gone) gone(project, path);
    });
  }

  /// The menu of a file or folder, or of a project (an empty path).
  function menuOf(e, project, path, dir, at = e) {
    e.preventDefault();
    e.stopPropagation();
    picked = key(project, path);
    paint();
    const inside = dir ? path : folderOf(path);
    const list = [];
    if (!dir) list.push(["Open", () => work.openFile?.(project, path), false, "lucide/file-pen"], null);
    list.push(
      ["New file", () => begin(project, inside, "file"), false, "lucide/file-plus"],
      ["New folder", () => begin(project, inside, "folder"), false, "lucide/folder-plus"],
    );
    if (pluginOn("terminal")) {
      list.push(["Open terminal here", () => work.openTerminal(project, inside), false, "lucide/square-terminal"]);
    }
    if (dir) list.push(["Refresh", () => load(project, path), false, "lucide/refresh-cw"]);
    if (path) {
      list.push(
        null,
        ["Rename", () => begin(project, folderOf(path), "rename", leaf(path)), false, "pencil"],
        ["Delete", () => remove(project, path, dir), true, "trash"],
      );
    } else {
      list.push(null, ["Projects…", () => window.settingsOpen("conversation:projects"), false, "settings"]);
    }
    popup(at, list);
  }

  /// What a file, a folder or a project (at depth 0) looks like in the tree.
  function drawRow(entry, depth, open, colours) {
    const dir = entry.dir;
    const row = make("div", "node");
    row.classList.toggle("ignored", !!entry.ignored);
    row.classList.toggle("project", !depth);
    row.style.paddingLeft = `${6 + depth * 14}px`;
    const twist = make("i", dir ? "icon twist" : "icon twist none");
    if (dir) icon(twist, open ? "chevron-down" : "chevron-right");
    const [kind, tint] = dir ? [null, null] : kindOf(entry.name);
    const face = depth ? (dir ? (open ? "lucide/folder-open" : "lucide/folder") : `lucide/${kind}`) : "folder-code";
    const mark = symbol(face);
    if (tint && colours) {
      mark.style.color = tint;
      mark.classList.add("typed");
    }
    const name = make("span", "entry");
    name.textContent = entry.name;
    row.append(twist, mark, name);
    return row;
  }

  function node(project, path, entry, depth) {
    const dir = entry.dir;
    const row = drawRow(entry, depth, dir && opened.has(key(project, path)), view.files.colours);
    row.classList.toggle("on", picked === key(project, path));
    row.tabIndex = 0;
    if (entry.ignored) row.title = "Ignored by git: the seats do not read it";
    for (const mark of work.marks) {
      const marked = mark(project, path, dir);
      if (!marked) continue;
      row.classList.add(marked.className);
      const letter = make("span", `mark ${marked.className}`);
      letter.textContent = marked.letter;
      row.append(letter);
      row.title = [row.title, marked.title].filter(Boolean).join(" · ");
    }
    const go = () => {
      picked = key(project, path);
      if (dir) toggle(project, path);
      else {
        paint();
        work.openFile?.(project, path);
      }
    };
    row.onclick = go;
    row.oncontextmenu = (e) => menuOf(e, project, path, dir);
    row.onkeydown = (e) => {
      if (e.target !== row) return;
      if (e.key === "Enter") go();
      else if (e.key === "F2" && path) begin(project, folderOf(path), "rename", leaf(path));
      else if (e.key === "Delete" && path) remove(project, path, dir);
      else return;
      e.preventDefault();
    };
    if (!path) {
      const more = make("button", "bin", symbol("ellipsis-vertical"));
      more.title = "New file, new folder, refresh";
      more.onclick = (e) => {
        const at = more.getBoundingClientRect();
        menuOf(e, project, "", true, { clientX: at.left, clientY: at.bottom });
      };
      row.append(more);
    }
    return row;
  }

  function folder(project, dir, depth, out) {
    const making = naming && naming.project === project && naming.dir === dir ? naming : null;
    if (making && making.kind !== "rename") out.push(nameBox(depth));
    for (const entry of kids.get(key(project, dir)) ?? []) {
      if (entry.ignored && !view.files.ignored) continue;
      const path = join(dir, entry.name);
      if (making?.kind === "rename" && making.was === entry.name) out.push(nameBox(depth));
      else out.push(node(project, path, entry, depth));
      if (entry.dir && opened.has(key(project, path))) folder(project, path, depth + 1, out);
    }
  }

  function paint() {
    const out = [];
    (view?.projects ?? []).forEach((project, i) => {
      out.push(node(i, "", { name: project.name, dir: true }, 0));
      if (opened.has(key(i, ""))) folder(i, "", 1, out);
    });
    if (note) {
      const said = make("p", "problem");
      said.textContent = note;
      out.push(said);
    }
    const at = tree.scrollTop;
    tree.replaceChildren(...out);
    tree.scrollTop = at;
  }

  /// Drag a grip: `moved` is told how far the pointer went right, and the pane is placed again.
  function drag(grip, moved) {
    dragged(grip, () => {
      const at = moved.start();
      return (m, e) => {
        moved.to(at, m.clientX - e.clientX);
        work.place();
      };
    });
  }
  const width = (id) => $(id).getBoundingClientRect().width;
  const keep = (name, value, [least, most]) =>
    localStorage.setItem(name, Math.round(Math.min(Math.max(value, least), most)));

  // The pane's edge by the transcript: the editor's part of it, or the tree while it is alone.
  drag($("work-grip"), {
    start: () => ($("work").classList.contains("wide") ? ["work-width", width("work-main")] : ["tree-width", width("tree-right")]),
    to: ([name, was], by) => keep(name, $("work").classList.contains("left") ? was + by : was - by, name === "tree-width" ? TREE : [240, Infinity]),
  });
  $("work-grip").ondblclick = () => {
    localStorage.removeItem($("work").classList.contains("wide") ? "work-width" : "tree-width");
    work.place();
  };
  // Between the tree and the editor: one gets what the other gives.
  drag($("tree-grip"), {
    start: () => [width("tree-right"), width("work-main")],
    to: ([tree, main], right) => {
      const by = $("work").classList.contains("turned") ? -right : right;
      const most = Math.min(TREE[1], tree + main - MAIN_MIN);
      keep("tree-width", tree + by, [TREE[0], most]);
      keep("work-width", tree + main - Number(localStorage.getItem("tree-width")), [MAIN_MIN, Infinity]);
    },
  });
  $("tree-grip").ondblclick = () => {
    localStorage.removeItem("tree-width");
    work.place();
  };

  // Between the conversations and the tree under them.
  dragged($("side-grip"), () => {
    const was = $("tree-left").offsetHeight;
    const most = was + $("kept").offsetHeight - STACK_MIN;
    return (m, e) => {
      keep("tree-height", was + e.clientY - m.clientY, [STACK_MIN, Math.max(most, STACK_MIN)]);
      work.place();
    };
  });
  $("side-grip").ondblclick = () => {
    localStorage.removeItem("tree-height");
    work.place();
  };

  treeButton.onclick = () => work.toggleTree();

  window.addEventListener("resize", () => work.place());

  document.addEventListener("keydown", (e) => {
    if (!e.ctrlKey || e.altKey || e.shiftKey || e.key.toLowerCase() !== "b" || !view?.projects.length) return;
    // In a terminal the key is the program's.
    if (!$("settings").hidden || e.target.closest?.(".xterm")) return;
    e.preventDefault();
    work.toggle();
  });

  listen("files", (e) => {
    for (const [project, dir] of e.payload) if (kids.has(key(project, dir))) load(project, dir);
    for (const changed of work.changes) changed(e.payload);
  });

  // Opened after the tree was last drawn: the projects' folders are listed now.
  work.placed.push((open) => {
    if (!open || !view.files.open_projects) return;
    view.projects.forEach((_, i) => !kids.has(key(i, "")) && !opened.has(key(i, "")) && toggle(i, ""));
  });
})();
