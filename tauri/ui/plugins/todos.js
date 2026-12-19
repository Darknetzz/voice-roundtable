// The TODOs plugin's part of the page: a panel with the comments left for later in the projects'
// files, read when it is first seen and again as the files change. What they say reaches the
// page only as `textContent`.

(() => {
  const work = window.work;
  const ID = "todos";
  const on = () => pluginOn(ID) && pluginOn("workspace");
  const ICONS = { TODO: "lucide/circle", FIXME: "lucide/circle-exclamation-point", HACK: "lucide/hammer", XXX: "lucide/circle-exclamation-point" };

  // What each project was last found to hold, by its index, or why not; and those to read again.
  const lists = new Map();
  const stale = new Set();
  // Counts the conversations and project lists: an answer for an earlier one is dropped.
  let era = 0;
  let shelves = 0;
  let seen = false;
  let reading = false;
  let timer = null;

  const panel = make("div");
  panel.id = ID;

  /// Read again the projects that changed, one after the other, while the panel is on show.
  async function read() {
    if (reading || !seen || !on() || !view) return;
    reading = true;
    while (stale.size && seen && on()) {
      const [project] = stale;
      stale.delete(project);
      const asked = era;
      let list;
      try {
        list = await invoke("plugin", { id: ID, name: "list", args: { project } });
      } catch (e) {
        list = { todos: [], failed: String(e) };
      }
      if (asked !== era) continue;
      lists.set(project, list);
      paint();
    }
    reading = false;
  }
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(read, 1000);
  };

  /// Everything is to be read again: the projects are others.
  function all() {
    era++;
    lists.clear();
    stale.clear();
    (view?.projects ?? []).forEach((_, project) => stale.add(project));
    paint();
    read();
  }

  function note(text, bad) {
    const line = make("p", bad ? "problem" : "said");
    line.textContent = text;
    return line;
  }

  /// A row that opens a file, by a click or Enter.
  function opens(row, project, path, line) {
    row.tabIndex = 0;
    row.onclick = () => work.openFile?.(project, path, line);
    row.onkeydown = (e) => e.key === "Enter" && row.onclick();
    return row;
  }

  function todoRow(project, { path, line, mark, text }) {
    const said = make("span", "entry");
    said.textContent = text;
    const at = make("span", "where");
    at.textContent = String(line);
    const row = make("div", `node problem diag-${mark === "FIXME" || mark === "XXX" ? "warning" : "info"}`, symbol(ICONS[mark]), said, at);
    row.title = text;
    return opens(row, project, path, line);
  }

  function paint() {
    if (!on() || !view) return panel.replaceChildren();
    const out = [];
    view.projects.forEach((shelf, project) => {
      const list = lists.get(project);
      const name = make("span", "entry");
      name.textContent = shelf.name;
      const counts = make("span", "counts");
      if (list) counts.textContent = `${list.todos.length}${list.more ? "+" : ""}`;
      const again = () => (stale.add(project), read());
      out.push(make("div", "node project", symbol("folder-code"), name, counts, squareButton("lucide/refresh-cw", "Look again at the files", again)));
      if (!list) return out.push(note("Looking…"));
      if (list.failed) return out.push(note(list.failed, true));
      if (!list.todos.length) return out.push(note("None"));
      for (const [path, todos] of Map.groupBy(list.todos, (todo) => todo.path)) {
        const file = make("span", "entry");
        file.textContent = leaf(path);
        const where = make("span", "where");
        where.textContent = folderOf(path);
        const many = make("span", "mark");
        many.textContent = String(todos.length);
        const head = make("div", "node file", symbol("lucide/file"), file, where, many);
        head.title = path;
        out.push(opens(head, project, path), ...todos.map((todo) => todoRow(project, todo)));
      }
      if (list.more) out.push(note("There are more, not listed"));
    });
    const at = panel.scrollTop;
    panel.replaceChildren(...out);
    panel.scrollTop = at;
  }

  work.panels.push({ id: ID, name: "TODOs", icon: "lucide/list-todo", element: panel, on });

  // Nothing is read while the panel is out of sight.
  new IntersectionObserver((entries) => {
    seen = entries.at(-1).isIntersecting;
    read();
  }).observe(panel);

  // `.git` is the repository moving on, not a file of the project.
  work.changes.push((changed) => {
    if (!on()) return;
    for (const [project, folder] of changed) if (folder !== ".git") stale.add(project);
    soon();
  });

  // Turned on or off, or a project added at the end, which makes no reset.
  let wasOn = false;
  work.states.push(() => {
    const now = on();
    if (now !== wasOn || view.projects.length !== shelves) all();
    wasOn = now;
    shelves = view.projects.length;
  });
  work.resets.push(all);
})();
