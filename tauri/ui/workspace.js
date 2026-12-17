// The workspace: the files of the conversation's projects as a tree, where its parts sit in
// the window, and what the editor (`editor.js`) and the terminals (`terminal.js`) share. A
// file is named by its project's place in the list and its path inside it, never by a path of
// the disk. Names reach the page as `textContent` only.

(() => {
  const make = (tag, className, ...children) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    node.append(...children);
    return node;
  };
  const symbol = (name) => {
    const i = make("i", "icon");
    icon(i, name);
    return i;
  };
  const join = (dir, name) => (dir ? `${dir}/${name}` : name);
  const parent = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
  const leaf = (path) => path.slice(path.lastIndexOf("/") + 1);
  const key = (project, path) => `${project}:${path}`;

  // The least the transcript keeps of the window's width, as in style.css.
  const TALK_MIN = 340;
  // How wide the tree right of the transcript may be dragged, and the editor beside it.
  const TREE = [140, 600, 200];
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
  // The folders that are open, and what is in each folder that was listed.
  const opened = new Set();
  const kids = new Map();
  // A name being typed: for a new file or folder in `dir`, or for `was` when renaming.
  let naming = null;
  let picked = "";
  let note = "";
  // What the tree was last drawn for: the conversation and its projects.
  let shownFor = null;

  const work = (window.work = {
    /// Each is told when the conversation or its projects change: what was open is gone.
    resets: [],
    /// Each is told the folders something changed in on disk: `[project, folder]` pairs.
    changes: [],
    /// Each says whether it has something to show in the pane right of the transcript.
    parts: [],
    /// Open a file in the editor, or a terminal in a folder: set by `editor.js`, `terminal.js`.
    openFile: null,
    openTerminal: null,
    /// A file or folder was renamed or deleted in the tree.
    moved: [],
    gone: [],
    make,
    symbol,
    leaf,
    isOpen: () => localStorage.getItem("work-open") === "1" && !!view?.projects.length,
    /// The tree is shown while the workspace is open, unless its button hid it.
    treeShown: () => work.isOpen() && localStorage.getItem("tree-hidden") !== "1",
    /// The whole workspace (Ctrl+B): opened, it shows the tree again.
    toggle(open = !work.isOpen()) {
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
    buttons: () => (view?.projects.length ? [make("span", "work-buttons", treeButton, termButton)] : []),
    termButton,
    /// Put each part where the settings say, and show the pane if it holds anything.
    place() {
      if (!view) return;
      const open = work.isOpen();
      const shown = work.treeShown();
      const left = view.layout.tree === "left";
      const slot = $(left ? "tree-left" : "tree-right");
      if (tree.parentElement !== slot) slot.replaceChildren(tree);
      $("tree-left").hidden = !(shown && left);
      $("tree-right").hidden = left || !shown;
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
      const room = middle - $("history").offsetWidth - TALK_MIN - 1;
      const treeWide = right ? Math.max(Math.min(treeWidth(), TREE[1], room - (busy ? MAIN_MIN : 0)), TREE[0]) : 0;
      $("tree-right").style.width = `${treeWide}px`;
      const want = Number(localStorage.getItem("work-width")) || 520;
      $("work-main").style.width = `${Math.max(Math.min(want, room - treeWide), MAIN_MIN)}px`;
      for (const placed of work.placed) placed(open);
    },
    /// Each is told when the parts were placed, with whether the workspace is open.
    placed: [],
    /// A question with buttons, each `[label, what it does, whether it is the dangerous one]`.
    ask(text, buttons) {
      unask();
      const box = make("div");
      box.id = "ask";
      const row = make("div", "buttons");
      for (const [label, run, danger] of buttons) {
        const button = make("button", danger ? "danger" : "", label);
        button.onclick = () => {
          unask();
          run?.();
        };
        row.append(button);
      }
      box.append(make("section", "", make("p", "", text), row));
      box.onpointerdown = (e) => e.target === box && unask();
      box.onclick = (e) => e.stopPropagation();
      document.body.append(box);
      row.lastElementChild.focus();
    },
    /// Called with each new state: another conversation or other projects start the tree afresh.
    seen() {
      const now = { current: view.current, projects: view.projects.map((p) => `${p.name}\n${p.path}`) };
      const was = shownFor;
      shownFor = now;
      // A project added at the end leaves the others where they were.
      const kept = was && was.current === now.current && was.projects.every((p, i) => p === now.projects[i]);
      if (!kept) {
        opened.clear();
        kids.clear();
        naming = null;
        note = "";
        for (const reset of work.resets) reset();
      }
      if (!kept || was.projects.length !== now.projects.length) {
        // A project's own folder starts open.
        if (work.isOpen()) now.projects.forEach((_, i) => !opened.has(key(i, "")) && toggle(i, ""));
        paint();
      }
      work.place();
    },
  });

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
    work.ask(`Move ${leaf(path)}${dir ? " and all that is in it" : ""} to the recycle bin?`, [
      [
        "Delete",
        async () => {
          if (await act("ws_delete", { project, path }, parent(path))) for (const gone of work.gone) gone(project, path);
        },
        true,
      ],
      ["Keep it"],
    ]);
  }

  /// The menu of a file or folder, or of a project (an empty path).
  function menuOf(e, project, path, dir, at = e) {
    e.preventDefault();
    e.stopPropagation();
    picked = key(project, path);
    paint();
    const inside = dir ? path : parent(path);
    const list = [];
    if (!dir) list.push(["Open", () => work.openFile?.(project, path), false, "lucide/file-pen"], null);
    list.push(
      ["New file", () => begin(project, inside, "file"), false, "lucide/file-plus"],
      ["New folder", () => begin(project, inside, "folder"), false, "lucide/folder-plus"],
    );
    if (work.openTerminal) {
      list.push(["Open terminal here", () => work.openTerminal(project, inside), false, "lucide/square-terminal"]);
    }
    if (dir) list.push(["Refresh", () => load(project, path), false, "lucide/refresh-cw"]);
    if (path) {
      list.push(
        null,
        ["Rename", () => begin(project, parent(path), "rename", leaf(path)), false, "pencil"],
        ["Delete", () => remove(project, path, dir), true, "trash"],
      );
    } else {
      list.push(null, ["Projects…", () => window.settingsOpen("conversation:projects"), false, "settings"]);
    }
    popup(at, list);
  }

  function node(project, path, entry, depth) {
    const dir = entry.dir;
    const open = dir && opened.has(key(project, path));
    const row = make("div", "node");
    row.classList.toggle("ignored", !!entry.ignored);
    row.classList.toggle("on", picked === key(project, path));
    row.classList.toggle("project", !path);
    row.style.paddingLeft = `${6 + depth * 14}px`;
    row.tabIndex = 0;
    const twist = make("i", dir ? "icon twist" : "icon twist none");
    if (dir) icon(twist, open ? "chevron-down" : "chevron-right");
    const face = path ? (dir ? (open ? "lucide/folder-open" : "lucide/folder") : "lucide/file") : "folder-code";
    const name = make("span", "entry");
    name.textContent = entry.name;
    row.append(twist, symbol(face), name);
    if (entry.ignored) row.title = "Ignored by git: the seats do not read it";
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
      else if (e.key === "F2" && path) begin(project, parent(path), "rename", leaf(path));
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
    grip.onpointerdown = (e) => {
      grip.setPointerCapture(e.pointerId);
      const at = moved.start();
      grip.onpointermove = (m) => {
        moved.to(at, m.clientX - e.clientX);
        work.place();
      };
      grip.onpointerup = () => (grip.onpointermove = grip.onpointerup = null);
    };
  }
  const width = (id) => $(id).getBoundingClientRect().width;
  const keep = (name, value, [least, most]) =>
    localStorage.setItem(name, Math.round(Math.min(Math.max(value, least), most)));

  // The pane's left edge: the editor's part of it, or the tree while it is there alone.
  drag($("work-grip"), {
    start: () => ($("work").classList.contains("wide") ? ["work-width", width("work-main")] : ["tree-width", width("tree-right")]),
    to: ([name, was], by) => keep(name, was - by, name === "tree-width" ? TREE : [240, Infinity]),
  });
  $("work-grip").ondblclick = () => {
    localStorage.removeItem($("work").classList.contains("wide") ? "work-width" : "tree-width");
    work.place();
  };
  // Between the tree and the editor: one gets what the other gives.
  drag($("tree-grip"), {
    start: () => [width("tree-right"), width("work-main")],
    to: ([tree, main], by) => {
      const most = Math.min(TREE[1], tree + main - MAIN_MIN);
      keep("tree-width", tree + by, [TREE[0], most]);
      keep("work-width", tree + main - Number(localStorage.getItem("tree-width")), [MAIN_MIN, Infinity]);
    },
  });
  $("tree-grip").ondblclick = () => {
    localStorage.removeItem("tree-width");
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
    if (!open) return;
    view.projects.forEach((_, i) => !kids.has(key(i, "")) && !opened.has(key(i, "")) && toggle(i, ""));
  });
})();
