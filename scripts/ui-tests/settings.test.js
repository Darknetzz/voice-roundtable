// The settings window (tauri/ui/settings.js) opened, left or closed faster than the app answers:
// the last one opened must win, and one closed stays closed, whatever order the answers come in.
// Run with
//   node --test scripts/ui-tests/settings.test.js
// It needs Node alone: the page's own file runs against a DOM just big enough for it.

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = path.join(__dirname, "../../tauri/ui/settings.js");
// What the settings build with (`el`, `symbol`, `$`) runs first, as in the page.
const SHARED = path.join(__dirname, "../../tauri/ui/dom.js");
const LISTS = path.join(__dirname, "../../tauri/ui/lists.js");
const IDS = ["about", "back", "close-x", "me-settings", "nav", "nav-side", "only-here", "open-settings", "page", "saved", "seek", "settings", "sought", "title", "to-app"];

class Element {
  children = [];
  classList = { add() {}, contains: () => false, remove() {}, toggle() {} };
  dataset = {};
  scrollTop = 0;
  style = { setProperty() {} };
  drawn = 0;
  constructor(tag = "") {
    this.tagName = tag.toUpperCase();
  }
  append(...children) {
    this.children.push(...children);
  }
  replaceChildren(...children) {
    this.children = children;
    this.drawn += 1;
  }
  addEventListener(on, act) {
    if (on === "focusout") this.left = act;
    if (on === "change") this.changed = act;
  }
  contains() {
    return false;
  }
  focus() {}
  remove() {}
  select() {}
  setAttribute() {}
  querySelector() {
    return new Element();
  }
}

/// What the app answers to `settings`, with only what the pages opened here read.
const answer = () => ({
  config: { volume: 100, sound_volume: 80, prompt: {}, seat: [], preset: [], snippet: [], plugins: { voice: true, scenarios: true, workspace: true, terminal: true, handoff: true } },
  cast: [],
  wordings: [
    { key: "links", title: "Links", when: "Always", source: "app", app: "Links: as {human} sees them.", needs: "" },
    { key: "notes", title: "Notes", when: "Always", source: "app", app: "Notes: in <note>.", needs: "<note>" },
  ],
  max_wording: 2000,
  servers: [],
  connectors: [],
  plugins: [],
  build: "Voice Roundtable 0.0.0",
  built: "0",
  changelog: "## [0.0.0] - 2026-01-01\n\n- A thing\n",
  dependencies: "# Dependencies\n\n## Crates\n\nA thing\n",
});

/// Let everything that can go on do so.
const settled = () => new Promise((done) => setImmediate(done));

/// The page with its settings closed. Each `settings` it asks for waits in `asked`, and the
/// commands of Import/Export in `held`, by name, to be called with their answer.
function start() {
  const elements = Object.fromEntries(IDS.map((id) => [id, new Element()]));
  elements.settings.hidden = elements.back.hidden = true;
  const asked = [];
  const notes = { now: [] }; // what `notes_here` answers
  const sources = { now: null, list: [] }; // what `scenario_source` and `scenarios` answer
  const clis = { now: Promise.resolve({ default: null, models: [] }) }; // what `cli_models` answers
  const held = { default_settings: null, import_pick: null, import_take: null };
  const row = (entry, depth, open, colours) => Object.assign(new Element("div"), { children: [entry.name, `${entry.name} ${open} ${colours}`] });
  const window = { appearance() {}, work: { row } }; // the tree's own row, as workspace.js gives it
  const view = { current: 1, cast: [], absent: [], templates: [], connectors: [], projects: [], plugins: ["voice", "scenarios", "workspace", "terminal", "handoff"], brief: "" };
  const invoke = (command, sent) =>
    said.push([command, sent]) && command in held
      ? new Promise((resolve) => (held[command] = resolve))
      : command === "settings"
      ? new Promise((resolve, reject) => asked.push({ answer: (more) => resolve({ ...answer(), ...more }), fail: () => reject(new Error("no answer")) }))
      : command === "scenario_source"
      ? Promise.resolve(sources.now)
      : command === "scenarios"
      ? Promise.resolve(sources.list)
      : command === "cli_models"
      ? clis.now
      : command === "cli_login"
      ? Promise.resolve(clis.login ?? null)
      : Promise.resolve(command === "notes_here" ? notes.now : null);
  const stored = {}; // `localStorage`
  const said = []; // every command with what it was sent
  const document = { activeElement: null, body: new Element("body"), addEventListener() {}, createElement: (tag) => new Element(tag), getElementById: (id) => elements[id] ?? null };
  const context = vm.createContext({
    clearTimeout,
    console,
    document,
    invoke,
    localStorage: { getItem: (key) => stored[key] ?? null, setItem: (key, value) => (stored[key] = value) },
    markdown: String,
    Option: class extends Element {},
    rgb: String,
    setTimeout,
    structuredClone,
    view,
    window,
  });
  for (const file of [SHARED, LISTS, SOURCE]) vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  return { asked, clis, sources, context, document, elements, held, notes, said, stored, view, window };
}

/// Open the settings on `to` with nothing else going on.
async function opened(ui, to) {
  const open = ui.window.settingsOpen(to);
  await settled();
  for (const each of ui.asked.splice(0)) each.answer();
  await open;
}

/// Leave the settings on show for `to`: the read that puts the volume back is answered, and the
/// one for the new settings is returned, still waiting.
async function leaving(ui, go) {
  go();
  await settled();
  assert.equal(ui.asked.length, 2, "one read for the volume, one for the settings");
  const [volume, read] = ui.asked.splice(0);
  volume.answer();
  return read;
}

const TITLES = { app: "Settings", conversation: "This conversation" };
const SIDEBARS = { app: "App", conversation: "Conversation" };

/// The title, the sidebar and the page all belong to the same settings.
function shows({ elements }, scope, page) {
  assert.equal(elements.settings.hidden, false, "the window is open");
  assert.equal(elements.title.textContent, TITLES[scope]);
  assert.equal(elements.nav.children[0].children[0], SIDEBARS[scope]);
  assert.equal(elements.page.dataset.page, page);
}

const APP = ["about", "app", "about"];
const CONVERSATION = ["conversation:projects", "conversation", "projects"];

for (const [first, last] of [[CONVERSATION, APP], [APP, CONVERSATION]]) {
  for (const order of [[0, 1], [1, 0]]) {
    test(`${first[1]} then ${last[1]}, answered ${order[0] ? "in reverse" : "in order"}`, async () => {
      const ui = start();
      const opens = [ui.window.settingsOpen(first[0]), ui.window.settingsOpen(last[0])];
      await settled();
      // One overtaken early enough need not ask at all.
      for (const i of order) ui.asked[i]?.answer(), await settled();
      await Promise.all(opens);
      shows(ui, last[1], last[2]);
    });
  }
}

test("a plugin's page is there only while the plugin is on", async () => {
  for (const [id, name, on] of [["scenarios", "Scenarios", true], ["scenarios", "Scenarios", false], ["phone", "Phone", true], ["phone", "Phone", false]]) {
    const ui = start();
    const open = ui.window.settingsOpen(on ? "general" : id);
    await settled();
    const { config } = answer();
    ui.asked[0].answer({ config: { ...config, plugins: { [id]: on }, phone: { port: 4747, address: "" } }, plugins: [{ id, name, tags: [], requires: null }] });
    await open.catch(() => {});
    const listed = ui.elements.nav.children.flatMap((each) => each.children).filter((each) => typeof each === "string");
    assert.equal(listed.includes(name), on);
    if (!on) shows(ui, "app", "plugins");
  }
});

/// Two opens with both reads under way: the first has asked before the second starts.
async function overlapping() {
  const ui = start();
  const opens = [ui.window.settingsOpen(CONVERSATION[0])];
  await settled();
  opens.push(ui.window.settingsOpen(APP[0]));
  await settled();
  assert.equal(ui.asked.length, 2);
  return { ui, opens };
}

test("an overtaken answer changes nothing, before or after the newest", async () => {
  for (const order of [[0, 1], [1, 0]]) {
    const { ui, opens } = await overlapping();
    ui.asked[order[0]].answer();
    await settled();
    if (order[0] === 0) assert.equal(ui.elements.settings.hidden, true, "not opened by the overtaken one");
    ui.asked[order[1]].answer();
    await Promise.all(opens);
    shows(ui, "app", "about");
  }
});

test("a failed read that was overtaken is of no matter", async () => {
  const { ui, opens } = await overlapping();
  ui.asked[0].fail();
  await settled();
  ui.asked[1].answer();
  await Promise.all(opens);
  shows(ui, "app", "about");
});

test("going back is overtaken by a newer open", async () => {
  const ui = start();
  await opened(ui, "conversation:projects");
  await opened(ui, "about");
  assert.equal(ui.elements.back.hidden, false);
  const back = await leaving(ui, () => ui.elements.back.onclick());
  const open = ui.window.settingsOpen("plugins");
  await settled();
  ui.asked[0].answer();
  await open;
  ui.elements.page.scrollTop = 40;
  back.answer();
  await settled();
  shows(ui, "app", "plugins");
  assert.equal(ui.elements.page.scrollTop, 40, "its scroll position is left alone");
});

test("going back to the other settings lands on the page left, where it was scrolled to", async () => {
  const ui = start();
  await opened(ui, "conversation:projects");
  ui.elements.page.scrollTop = 25;
  await opened(ui, "about");
  const back = await leaving(ui, () => ui.elements.back.onclick());
  back.answer();
  await settled();
  shows(ui, "conversation", "projects");
  assert.equal(ui.elements.page.scrollTop, 25);
});

test("after a failed read the window is closed and has no way back", async () => {
  const ui = start();
  await opened(ui, "about");
  let open;
  const read = await leaving(ui, () => (open = ui.window.settingsOpen("conversation:projects")));
  const failed = assert.rejects(open, /no answer/);
  read.fail();
  await failed;
  assert.equal(ui.elements.settings.hidden, true);
  await opened(ui, "plugins");
  shows(ui, "app", "plugins");
  assert.equal(ui.elements.back.hidden, true);
});

test("an answer about the conversation's seats is not drawn over settings opened since", async () => {
  const ui = start();
  await opened(ui, "conversation:projects");
  ui.view.full = true;
  ui.window.settingsSeen(ui.view);
  await settled();
  const [seats] = ui.asked.splice(0);
  await opened(ui, "about");
  const { drawn } = ui.elements.page;
  seats.answer();
  await settled();
  shows(ui, "app", "about");
  assert.equal(ui.elements.page.drawn, drawn);
});

/// The button on the page that says `label`, pressed.
async function press(ui, label) {
  const find = (node) => (node.children ?? []).includes(label) && node.onclick ? node : (node.children ?? []).map(find).find(Boolean);
  const button = find(ui.elements.page);
  assert.ok(button, `a button "${label}"`);
  button.onclick();
  await settled();
}

test("a plugin's page opens from Plugins and goes back to it", async () => {
  const ui = start();
  const open = ui.window.settingsOpen("plugins");
  await settled();
  const [read] = ui.asked.splice(0);
  read.answer({
    plugins: [
      { id: "git", name: "Git", about: "", icon: "lucide/git-branch", tags: ["core"], since: "0.7.0", needs: "Git", features: ["Marks"], version: "0.9.0", by_default: true, tools: [["git_log", "Lists"]] },
    ],
    config: { ...answer().config, git: { diff: "lines", fetch_mins: 0 } },
  });
  await open;
  const has = (node, text) => (node.children ?? []).some((child) => child === text || has(child, text));
  assert.ok(has(ui.elements.page, "core"), "its tag is in the list");
  await press(ui, "Settings");
  shows(ui, "app", "plugin-git");
  assert.ok(has(ui.elements.page, "core"), "its tag is on its page");
  await press(ui, "Plugins");
  shows(ui, "app", "plugins");
});

test("plugins are listed by whether they are on, and one whose whole is off is not", async () => {
  const drawn = async (plugins) => {
    const ui = start();
    const open = ui.window.settingsOpen("plugins");
    await settled();
    const [read] = ui.asked.splice(0);
    const all = [["board"], ["markdown"], ["dice", "markdown"], ["todos"]];
    read.answer({
      plugins: all.map(([id, requires = null]) => ({ id, name: id, about: "", icon: "lucide/x", tags: [], requires })),
      config: { ...answer().config, plugins },
    });
    await open;
    const words = [];
    const walk = (node) => (typeof node === "string" ? words.push(node) : (node.children ?? []).forEach(walk));
    walk(ui.elements.page);
    return words.filter((word) => ["Enabled", "Disabled", ...all.map(([id]) => id)].includes(word));
  };
  const on = { board: true, markdown: true, dice: true, todos: true };
  assert.deepEqual(await drawn({ ...on, markdown: false }), ["Enabled", "board", "todos", "Disabled", "markdown", "dice"]);
  assert.deepEqual(await drawn(on), ["Enabled", "board", "markdown", "dice", "todos"], "no heading over nothing");
});

test("the list of plugins says how many settings each has, and About where there are none", async () => {
  const listed = async (on) => {
    const ui = start();
    const open = ui.window.settingsOpen("plugins");
    await settled();
    const ids = ["voice", "phone", "workspace", "terminal", "git", "memories", "board"];
    ui.asked.splice(0)[0].answer({
      plugins: ids.map((id) => ({ id, name: id, about: "", icon: "lucide/x", tags: [], requires: null })),
      config: {
        ...answer().config,
        ...WORKSPACE(),
        plugins: Object.fromEntries(ids.map((id) => [id, on])),
        git: { diff: "lines", fetch_mins: 0 },
        phone: { port: 4747, address: "" },
        stt: { languages: ["en"], silence_ms: 900, threshold: 0.01, talk_over: false },
        hotkeys: {},
      },
    });
    await open;
    const all = (node) => (node.children ?? []).flatMap((child) => [child, ...all(child)]);
    const words = (node) => all(node).filter((each) => typeof each === "string").join(" ");
    const buttons = all(ui.elements.page).filter((each) => each.tagName === "BUTTON").map(words).filter((said) => /^(Settings|About)/.test(said));
    return Object.fromEntries(ids.map((id, at) => [id, buttons[at]]));
  };
  const said = await listed(true);
  assert.equal(said.voice, "Settings 7");
  assert.equal(said.phone, "Settings 2");
  assert.equal(said.git, "Settings 2");
  // Tick boxes without a label have no text in this DOM, and are not counted here as they are in the app.
  assert.equal(said.workspace, "Settings 5", "the row that leads to Appearance is no setting");
  assert.match(said.terminal, /^Settings \d+$/);
  assert.equal(said.memories, "About", "a list of things is no setting");
  assert.equal(said.board, "About");
  assert.deepEqual(await listed(false), said, "the same while they are off");
});

test("Voice's page leads to the Call page only while Voice is on", async () => {
  for (const on of [true, false]) {
    const ui = start();
    const open = ui.window.settingsOpen("plugin-voice");
    await settled();
    const voice = { id: "voice", name: "Voice", about: "", icon: "lucide/x", tags: [], requires: null, since: "0.2.0", version: "0.26.0", needs: "", by_default: true, features: [], tools: [] };
    ui.asked.splice(0)[0].answer({ plugins: [voice], config: { ...answer().config, plugins: { voice: on } } });
    await open;
    const all = (node) => (node.children ?? []).flatMap((child) => [child, ...all(child)]);
    const link = all(ui.elements.page).find((each) => each.tagName === "BUTTON" && each.children.some((said) => `${said}`.startsWith("Sound,")));
    assert.equal(link.disabled, !on);
  }
});

test("what new seats get has a page of its own, with the voices to pick from", async () => {
  const ui = start();
  const open = ui.window.settingsOpen("seats");
  await settled();
  const [read] = ui.asked.splice(0);
  read.answer({
    voices: ["af_heart", "bm_lewis"],
    config: { ...answer().config, auto: { when: "always", name: "random", colour: true, excluded: ["bm_lewis"] } },
  });
  await open;
  const has = (node, text) => (node.children ?? []).some((child) => child === text || has(child, text));
  shows(ui, "app", "seats");
  assert.ok(has(ui.elements.page, "1 of 2 voices"));
  assert.ok(has(ui.elements.nav, "New seats"), "listed in the sidebar");
  await press({ elements: { page: ui.elements.nav } }, "Plugins");
  shows(ui, "app", "plugins");
  ui.elements.back.onclick();
  await settled();
  shows(ui, "app", "seats");
});

/// Whether `text` is somewhere under `node`.
const holds = (node, text) => (node.children ?? []).some((child) => child === text || holds(child, text));

/// The settings opened on a tab of the Workspace page, with `more` set in them.
async function workspaceAt(tab, more = {}) {
  const ui = start();
  const open = ui.window.settingsOpen(tab);
  await settled();
  const { config } = answer();
  const [read] = ui.asked.splice(0);
  read.answer({
    plugins: ["workspace", "terminal"].map((id) => ({ id, name: id, tags: [], requires: null })),
    config: {
      ...config,
      plugins: { workspace: true, terminal: more.on ?? true },
      workspace: { editor: "right", tree: "right", terminal: "right" },
      files: { ignored: true, colours: true, open_projects: true, rows: "normal", ...more.files },
      editor: { wrap: false, line_numbers: true, detect_indent: true, tabs: false, indent: 4, ...more.editor },
      terminal: { shell: "", args: [], close_on_switch: true, copy_on_select: false, blink: true, cursor: "block", scrollback: 5000 },
    },
  });
  await open;
  shows(ui, "app", tab);
  return ui;
}

test("the Workspace page's samples are drawn as the settings being edited say", async () => {
  const drawn = async (more) => (await workspaceAt("workspace", more)).elements.page;
  const cursor = (page) => seekNode(page, (node) => node.className === "cursor cursor-block blink");
  let page = await drawn();
  assert.ok(holds(page, "target") && holds(page, "ideas.md") && holds(page, "main.rs false true"));
  assert.ok(holds(page, "Spaces: 4") && holds(page, "6"));
  assert.ok(cursor(page));
  page = await drawn({ on: false, files: { ignored: false, colours: false, open_projects: false }, editor: { tabs: true, line_numbers: false } });
  assert.ok(!holds(page, "target") && !holds(page, "ideas.md") && holds(page, "main.rs false false"));
  assert.ok(holds(page, "\t\t") && !holds(page, "Spaces: 4") && !holds(page, "6"));
  assert.ok(!cursor(page), "no terminal while they are off");
});

test("the Workspace page's tabs hold a part's settings each, all under one entry", async () => {
  const OWN = { workspace: "Coloured icons", "workspace-editor": "Line numbers", "workspace-terminal": "Blinking cursor" };
  const strip = (ui) => seekNode(ui.elements.page, (node) => node.className === "page-tabs");
  const names = (ui) => strip(ui).children.map((tab) => tab.children.at(-1));
  for (const tab of Object.keys(OWN)) {
    const ui = await workspaceAt(tab);
    for (const [key, text] of Object.entries(OWN)) assert.equal(holds(ui.elements.page, text), key === tab, `${text} on ${tab}`);
    assert.ok(seekNode(ui.elements.page, (node) => node.id === "workspace-preview"), "each has the preview");
    assert.deepEqual(names(ui), ["Files", "Editor", "Terminals"]);
    assert.deepEqual(ui.elements.nav.children.filter((node) => node.className === "on").map((node) => node.children.at(-1)), ["Workspace"]);
  }
  const ui = await workspaceAt("workspace");
  strip(ui).children[1].onclick();
  shows(ui, "app", "workspace-editor");
  assert.match(ui.elements.back.title, /^Back to Workspace: Files/);
  const press = (key, more) => strip(ui).onkeydown({ key, preventDefault() {}, ...more });
  press("ArrowRight");
  shows(ui, "app", "workspace-terminal");
  press("ArrowRight");
  shows(ui, "app", "workspace");
  press("ArrowLeft", { altKey: true });
  shows(ui, "app", "workspace"); // that is the Back button's
  const off = await workspaceAt("workspace", { on: false });
  assert.deepEqual(names(off), ["Files", "Editor"]);
});

test("Servers and Connectors are drawn with something in their lists", async () => {
  const ui = start();
  const open = ui.window.settingsOpen("servers");
  await settled();
  const [read] = ui.asked.splice(0);
  read.answer({
    servers: [
      { table: "ollama", was: "ollama", name: "", url: "http://localhost:11434/v1", model: "", tools: "sent", has_key: false, headers: [], enabled: true, alternate: false, api: "chat" },
      { table: "claude2", was: "claude2", name: "Claude API", url: "https://api.anthropic.com/v1", model: "", tools: "sent", has_key: true, headers: [], enabled: true, alternate: false, api: "messages" },
    ],
    connectors: [{ name: "chess", was: "chess", url: "https://example.com/mcp", tools: [], headers: [], seats: [], enabled: true, default: true }],
  });
  await open;
  shows(ui, "app", "servers");
  assert.ok(holds(ui.elements.page, "[ollama]") && holds(ui.elements.page, "[claude2]"));
  await press({ elements: { page: ui.elements.nav } }, "Connectors");
  shows(ui, "app", "connectors");
  assert.ok(holds(ui.elements.page, "[chess]"));
});

test("a preset or snippet with nothing put in it is not saved and is gone once its page is left", async () => {
  for (const kind of ["preset", "snippet"]) {
    const ui = start();
    const open = ui.window.settingsOpen(`${kind}s`);
    await settled();
    const item = (name, text = "") => ({ name, text });
    ui.asked.splice(0)[0].answer({ config: { ...answer().config, [kind]: [item("Kept", "words")] } });
    await open;
    const page = ui.elements.page;
    const type = (text) => {
      const box = seekNode(page, (node) => node.tagName === "INPUT");
      box.value = text;
      box.oninput();
    };
    await press(ui, `Add a ${kind}`);
    shows(ui, "app", `${kind}-1`);
    ui.window.settingsClose();
    await settled();
    const sent = () => ui.said.filter(([command]) => command === "apply_settings").at(-1)[1].config[kind].map(({ name }) => name);
    assert.deepEqual(sent(), ["Kept"], "the blank one is not sent");

    ui.asked.splice(0).forEach((each) => each.answer());
    const again = ui.window.settingsOpen(`${kind}s`);
    await settled();
    ui.asked.splice(0).forEach((each) => each.answer({ config: { ...answer().config, [kind]: [item("Kept", "words")] } }));
    await again;
    await press(ui, `Add a ${kind}`);
    await press(ui, `${kind[0].toUpperCase()}${kind.slice(1)}s`);
    shows(ui, "app", `${kind}s`);
    assert.ok(holds(page, "Kept") && !holds(page, `New ${kind}`), "gone from the list gone back to");
    await press(ui, `Add a ${kind}`);
    await press(ui, "Duplicate");
    shows(ui, "app", `${kind}-1`);
    assert.ok(holds(page, `New ${kind} (copy)`), "the copy moved up with its page");
    type("Mine");
    ui.window.settingsClose();
    await settled();
    assert.deepEqual(sent(), ["Kept", "Mine"], "a name is something put in");
  }
});

test("a scenario's page tells the app when it is left, but not when it starts", async () => {
  const ui = start();
  const data = { title: "New scenario", summary: "", tags: [], shared: "", opening: "", characters: [["Someone", ""]], players: [], genders: [], groups: [], real: [], modifiers: [] };
  ui.held.scenario_get = ui.held.scenarios = null;
  ui.window.scenarioStart = () => {};
  const left = () => ui.said.filter(([command]) => command === "scenario_left").length;
  const open = async () => {
    await opened(ui, "scenario-New");
    ui.held.scenario_get(structuredClone(data));
    await settled();
  };
  await open();
  await press(ui, "Scenarios");
  await settled();
  assert.equal(left(), 1);
  await open();
  await press(ui, "Start");
  await settled();
  assert.equal(left(), 1);
});

/// The first node under `node` that `is`.
const seekNode = (node, is) => (node.children ?? []).map((child) => (is(child) ? child : seekNode(child, is))).find(Boolean);

test("what is hidden is left out of its list until asked for, and stays in place when just hidden", async () => {
  const server = (table, enabled) => ({ table, was: table, name: "", url: "http://localhost/v1", model: "", tools: "sent", has_key: false, headers: [], enabled, alternate: false, api: "chat" });
  const link = (name, hidden) => ({ name, was: name, url: "https://example.com/mcp", tools: [], headers: [], seats: [], default: false, hidden });
  const seat = (name, enabled, tags) => ({ name, agent: "claude", provider: "", enabled, tags, colour: [1, 2, 3], voice: "af_heart", icon: "", model: "" });
  const more = {
    agents: [],
    servers: [server("used", true), server("unused", false)],
    connectors: [link("chess", false), link("old", true)],
    config: { ...answer().config, seat: [seat("Ada", true, ["work"]), seat("Bram", false, ["spare"])] },
  };
  const ui = start();
  const page = ui.elements.page;
  const open = async (to) => {
    const opening = ui.window.settingsOpen(to);
    await settled();
    for (const each of ui.asked.splice(0)) each.answer(structuredClone(more));
    await opening;
  };
  const tick = (label) => {
    const found = seekNode(page, (node) => node.className?.startsWith?.("check") && holds({ children: [node] }, label));
    assert.ok(found, `a tick "${label}"`);
    const input = found.children[0];
    input.checked = !input.checked;
    return input.onchange();
  };
  for (const [to, used, unused] of [["servers", "[used]", "[unused]"], ["connectors", "[chess]", "[old]"], ["agents", "Ada", "Bram"]]) {
    await open(to);
    assert.ok(holds(page, used) && !holds(page, unused), `${to}: hidden at first`);
    if (to === "agents") assert.ok(holds(page, "work") && !holds(page, "spare"), "nor its tag");
    tick("Show hidden (1)");
    assert.ok(holds(page, unused) && holds(page, "Hidden"), `${to}: shown when asked for`);
    tick("Show hidden (1)");
    assert.ok(!holds(page, unused));
  }
  // Off by default is not hidden.
  await open("connectors");
  assert.ok(holds(page, "Off by default"));
  // One just unticked stays until the page is left.
  await open("agents");
  tick("Ada");
  assert.ok(holds(page, "Ada") && holds(page, "Show hidden (2)"));
  await press({ elements: { page: ui.elements.nav } }, "General");
  await press({ elements: { page: ui.elements.nav } }, "Agents");
  assert.ok(!holds(page, "Ada") && holds(page, "All 2 are hidden."));
});

test("a seat's page lists its notes as text and follows new ones", async () => {
  const ui = start();
  const seat = { name: "Ada", agent: "claude", voice: "af_heart", speed: 1, model: "", colour: [1, 2, 3], instructions: "" };
  ui.view.cast = [["Ada"]];
  ui.view.lines = [{ kind: "aside", name: "Ada notes", text: "<b>W1</b>" }];
  ui.notes.now = [{ other: null, text: "<b>W1</b>" }];
  const open = ui.window.settingsOpen("seat:Ada");
  await settled();
  ui.asked.splice(0)[0].answer({ cast: [seat, { ...seat, name: "Bob", icon: "lucide/star", colour: [4, 5, 6] }], fixed: [], voices: ["af_heart"], max_name: 20, agents: [] });
  await open;
  await settled();
  shows(ui, "conversation", "cast-0");
  assert.ok(holds(ui.elements.page, "<b>W1</b>"));
  const { drawn } = ui.elements.page;
  ui.view.lines.push({ kind: "aside", name: "Bob notes for Ada", text: "B2" });
  ui.notes.now = [{ other: null, text: "<b>W1</b>" }, { other: ["from", "Bob"], text: "B2" }, { other: ["to", "Eve"], text: "C3" }];
  ui.window.settingsSeen(ui.view);
  await settled();
  assert.ok(holds(ui.elements.page, "B2"));
  const [bob, eve] = all(pick(ui.elements.page, (node) => node.className === "notes"), (node) => node.className === "named");
  assert.equal(bob.style.color, "4,5,6", "the other seat is in its colour");
  assert.ok(holds(eve, "Eve") && !eve.style.color, "one with no seat here has only a name");
  assert.equal(ui.elements.page.drawn, drawn, "the page itself is not drawn again");
});

/// The first element under `node` that `is` holds for.
const pick = (node, is) => (node.children ?? []).reduce((found, child) => found ?? (is(child) ? child : pick(child, is)), undefined);
const inside = (node, at) => node === at || (node.children ?? []).some((child) => inside(child, at));

test("a seat's page is left alone while its name is typed, and drawn again once the box is left", async () => {
  const ui = start();
  const { page } = ui.elements;
  page.contains = (at) => inside(page, at);
  const seat = { name: "Ada", agent: "claude", voice: "af_heart", speed: 1, model: "", colour: [1, 2, 3], instructions: "" };
  const given = (name) => ({ cast: [{ ...seat, name }], fixed: [], voices: ["af_heart"], max_name: 20, agents: [] });
  ui.view.cast = [["Ada"]];
  const open = ui.window.settingsOpen("seat:Ada");
  await settled();
  ui.asked.splice(0)[0].answer(given("Ada"));
  await open;
  const box = pick(page, (node) => node.id === "seat-name");
  ui.document.activeElement = box;
  box.type = "text";
  box.value = "Adal";
  box.oninput(true);
  // What was saved comes back while more is typed.
  ui.view.cast = [["Adal"]];
  ui.window.settingsSeen(ui.view);
  await settled();
  box.value = "Adaline";
  box.oninput(true);
  const { drawn } = page;
  // `follow` may first apply what is waiting.
  for (let i = 0; i < 3; i++) {
    ui.asked.splice(0).forEach((each) => each.answer(given("Adal")));
    await settled();
  }
  assert.equal(page.drawn, drawn, "not drawn under the caret");
  assert.equal(pick(page, (node) => node.id === "seat-name"), box);
  assert.equal(box.value, "Adaline");
  box.onblur();
  assert.equal(box.value, "Adaline", "what was typed since is kept");
  ui.document.activeElement = ui.document.body;
  ui.elements.page.contains = () => false;
  ui.elements.page.left();
  await new Promise((done) => setTimeout(done, 5));
  assert.equal(page.drawn, drawn + 1);
  assert.equal(pick(page, (node) => node.id === "seat-name").value, "Adaline");
});

/// The page of a seat of this conversation, at Claude's CLI, which offers these models.
async function claudeSeat(model, offered, login) {
  const ui = start();
  ui.clis.login = login;
  ui.clis.now = offered;
  offered.catch(() => {});
  const seat = { name: "Ada", agent: "claude", voice: "af_heart", speed: 1, model, colour: [1, 2, 3], instructions: "" };
  ui.view.cast = [["Ada"]];
  const open = ui.window.settingsOpen("seat:Ada");
  await settled();
  ui.asked.splice(0)[0].answer({ cast: [seat], fixed: [], voices: ["af_heart"], max_name: 20, agents: [] });
  await open;
  await settled();
  const { page } = ui.elements;
  const list = () => pick(page, (node) => node.tagName === "SELECT" && holds(node, "Another…"));
  const typed = () => pick(page, (node) => node.placeholder === "The CLI's own default");
  return { ui, page, list, typed };
}
const OFFERED = { default: "claude-big-2", models: [{ id: "big", label: "Big · claude-big-2" }, { id: "small", label: "Small" }] };

test("a CLI's models are a list with its default named, and any other can still be typed", async () => {
  const { ui, list, typed } = await claudeSeat("", Promise.resolve(OFFERED));
  const options = list().children;
  assert.deepEqual(options.map((each) => each.children[0]), ["The CLI's own default · claude-big-2", "Big · claude-big-2", "Small", "Another…"]);
  assert.equal(options[0].selected, true);
  assert.equal(typed(), undefined);
  assert.deepEqual({ ...ui.said.find(([command]) => command === "cli_models")[1] }, { agent: "claude", again: false });
  list().value = "small";
  list().onchange();
  options.at(-1).selected = true;
  list().onchange();
  assert.equal(typed().value, "small", "the box starts from the one picked");
  assert.equal(list(), undefined);
});

test("a seat at Claude's CLI says what that is signed in with, where the CLI does", async () => {
  const at = async (login) => (await claudeSeat("", Promise.resolve(OFFERED), login)).page;
  assert.ok(holds(await at("console"), "Signed in with: API key (Console)"));
  assert.ok(holds(await at("subscription"), "Signed in with: Claude subscription"));
  const out = await at("none");
  assert.ok(holds(out, "Not signed in. Run ") && holds(out, "claude auth login"));
  for (const unknown of [null, "later"]) {
    const page = await at(unknown);
    assert.ok(!holds(page, "Not signed in. Run ") && !Object.values({ a: "Signed in with: API key (Console)", b: "Signed in with: Claude subscription" }).some((text) => holds(page, text)));
  }
});

test("a model its CLI does not list is kept, and without a list there is the box", async () => {
  const { list } = await claudeSeat("older", Promise.resolve(OFFERED));
  const own = list().children.find((each) => each.value === "older");
  assert.equal(own.selected, true);
  assert.equal(own.children[0], "older · not listed");
  const { page, list: none, typed } = await claudeSeat("older", Promise.reject("not signed in"));
  assert.equal(none(), undefined);
  assert.equal(typed().value, "older");
  assert.ok(holds(page, "No list of models: not signed in"));
});

test("a project's code agent has the same list, its default not named", async () => {
  const ui = start();
  ui.clis.now = Promise.resolve(OFFERED);
  ui.view.projects = [{ name: "app", path: "C:/app", coder: "codex", model: "", thinking: "high", session: null, fork: false }];
  await opened(ui, "conversation:projects");
  await settled();
  assert.equal(ui.said.find(([command]) => command === "cli_models")[1].agent, "gpt");
  const list = pick(ui.elements.page, (node) => node.tagName === "SELECT" && holds(node, "Another…"));
  assert.equal(list.children[0].children[0], "Its own default");
  list.value = "small";
  list.onchange();
  assert.equal(ui.said.find(([command]) => command === "tune_coder")[1].model, "small");
});

test("whether work runs without asking is said by the app, the conversation and each project", async () => {
  const ui = start();
  ui.view.projects = [{ name: "app", path: "C:/app", coder: "codex", model: "", thinking: "", session: null, fork: false, auto: false }];
  ui.view.auto_run = true;
  await opened(ui, "conversation:projects");
  const [own, project] = ["As in Settings (off)", "As in this conversation (on)"].map((label) =>
    pick(ui.elements.page, (node) => node.tagName === "SELECT" && holds(node, label)));
  assert.deepEqual([own, project].map((list) => list.children.find((each) => each.selected).value), ["on", "off"]);
  const sent = (command) => ui.said.filter(([said]) => said === command).map(([, args]) => ({ ...args }));
  own.value = "app";
  own.onchange();
  assert.deepEqual(sent("set_auto_run"), [{ on: null }]);
  project.value = "on";
  project.onchange();
  assert.deepEqual(sent("set_project_auto"), [{ project: "app", on: true }]);
});

test("a seat's connector that is off in the conversation is unticked and cannot be ticked", async () => {
  const ui = start();
  const seat = { name: "Ada", agent: "claude", voice: "af_heart", speed: 1, model: "", colour: [1, 2, 3], instructions: "", without: ["chess"] };
  const given = { cast: [seat], fixed: [], voices: ["af_heart"], max_name: 20, agents: [] };
  ui.view.cast = [["Ada"]];
  ui.view.connectors = [["casino", true], ["chess", true], ["wiki", false]].map(([name, on]) => ({ name, on, seats: [["Ada", name !== "chess"]] }));
  const open = ui.window.settingsOpen("seat:Ada");
  await settled();
  ui.asked.splice(0)[0].answer(given);
  await open;
  const { page } = ui.elements;
  const plug = (name) => pick(page, (node) => node.tagName === "LABEL" && node.children.includes(name)).children[0];
  const shown = (name) => [!!plug(name).checked, !!plug(name).disabled];
  assert.deepEqual(shown("casino"), [true, false]);
  assert.deepEqual(shown("chess"), [false, false], "left out by its own choice");
  assert.deepEqual(shown("wiki"), [false, true]);
  // Its rows: Agent and Model stand together.
  const labels = [];
  const walk = (node) => (node.className?.startsWith?.("term") && labels.push(node.children[0].children[0]), (node.children ?? []).forEach(walk));
  walk(page);
  assert.equal(labels.indexOf("Model"), labels.indexOf("Agent") + 1);
  assert.ok(labels.includes("Agent"));
});

test("the conversation's instructions are saved when their box is left, not while typed", async () => {
  const ui = start();
  await opened(ui, "conversation:brief");
  const box = pick(ui.elements.page, (node) => node.tagName === "TEXTAREA");
  const sent = () => ui.said.filter(([command]) => command === "set_brief").map(([, { text }]) => text);
  box.value = "Be brief.";
  box.oninput();
  await settled();
  assert.deepEqual(sent(), []);
  box.onblur();
  box.onblur();
  await settled();
  assert.deepEqual(sent(), ["Be brief."]);
  assert.ok(holds(ui.elements.saved, "Saved"));
  assert.ok(!holds(ui.elements.page, "Save"));
});

test("the tick that shows notes unfolded is fold_notes off", async () => {
  const ui = start();
  const names = ["accent", "back", "panel", "edge", "text", "weak", "button", "select", "voice", "warn"];
  const appearance = { theme: "dark", colours: Object.fromEntries(names.map((name) => [name, [1, 2, 3]])), ui_font: "", message_font: "", code_font: "", message_size: 14, code_size: 13, line_spacing: 150, density: "comfortable", message_width: 860 };
  const open = ui.window.settingsOpen("appearance");
  await settled();
  ui.asked.splice(0)[0].answer({
    config: { ...answer().config, appearance, zoom: 100, fold_notes: true, show_thinking: false, unfold_thinking: false },
    look: [[10, 20], [10, 20], [100, 200], [400, 1200]], zoom: [75, 200], themes: [], fonts: [], palette: [],
  });
  await open;
  const box = (label) => pick(ui.elements.page, (node) => node.children?.[1] === label && node.children[0].type === "checkbox").children[0];
  const set = (label, on) => ((box(label).checked = on), box(label).onchange());
  assert.equal(box("Show the seats' notes unfolded").checked, false);
  set("Show the seats' notes unfolded", true);
  assert.equal(box("Show the seats' notes unfolded").checked, true);
  ui.window.settingsClose(); // which saves at once
  await settled();
  const [, { config }] = ui.said.find(([command]) => command === "apply_settings");
  assert.equal(config.fold_notes, false);
});

test("an accent goes with every theme, and Custom starts from the one on screen", async () => {
  const ui = start();
  ui.context.getComputedStyle = () => ({ color: "color(srgb 0.2 0.4 0.6)" });
  const open = ui.window.settingsOpen("appearance");
  await settled();
  ui.asked.splice(0)[0].answer({
    config: { ...answer().config, appearance: { theme: "nord", base: "", colours: {}, ui_font: "", message_font: "", code_font: "", message_size: 14, code_size: 13, line_spacing: 150, density: "comfortable", message_width: 860 }, zoom: 100 },
    look: [[10, 20], [10, 20], [100, 200], [400, 1200]], zoom: [75, 200], themes: [], fonts: [], palette: [],
  });
  await open;
  const titled = (title) => pick(ui.elements.page, (node) => node.title === title);
  const saved = async () => {
    ui.window.settingsClose(); // which saves at once
    await settled();
    return ui.said.findLast(([command]) => command === "apply_settings")[1].config.appearance;
  };
  assert.ok(titled("The theme's own").className.endsWith(" on"));
  assert.ok(!holds(ui.elements.page, "Start from"));
  titled("Pink").onclick();
  assert.ok(titled("Pink").className.endsWith(" on"));
  titled("Dracula").onclick();
  titled("Custom").onclick();
  assert.ok(holds(ui.elements.page, "Start from"));
  const back = pick(ui.elements.page, (node) => node.type === "color" && !node.title);
  assert.equal(back.value, "#336699");
  back.value = "#010203";
  back.oninput();
  back.onchange();
  pick(ui.elements.page, (node) => node.children?.[0] === "Reset all").onclick();
  // Elsewhere and back: Custom is as it was left.
  titled("Light").onclick();
  titled("Custom").onclick();
  const look = await saved();
  assert.equal(look.theme, "custom");
  assert.equal(look.base, "dracula");
  assert.deepEqual(Object.keys(look.colours), ["accent"]);
});

test("the theme's own accent takes away the one picked", async () => {
  const ui = start();
  ui.context.getComputedStyle = () => ({ color: "rgb(1, 2, 3)" });
  const open = ui.window.settingsOpen("appearance");
  await settled();
  ui.asked.splice(0)[0].answer({
    config: { ...answer().config, appearance: { theme: "dark", base: "", colours: { accent: [251, 126, 205] }, ui_font: "", message_font: "", code_font: "", message_size: 14, code_size: 13, line_spacing: 150, density: "comfortable", message_width: 860 }, zoom: 100 },
    look: [[10, 20], [10, 20], [100, 200], [400, 1200]], zoom: [75, 200], themes: [], fonts: [], palette: [],
  });
  await open;
  // One that is not among those ready is the picker's.
  assert.ok(pick(ui.elements.page, (node) => node.className === "swatch on" && node.tagName === "LABEL"));
  pick(ui.elements.page, (node) => node.title === "The theme's own").onclick();
  ui.window.settingsClose();
  await settled();
  const [, { config }] = ui.said.findLast(([command]) => command === "apply_settings");
  assert.deepEqual(Object.keys(config.appearance.colours), []);
});

test("Add a preset… is sorted by name within each tag, or newest first, and adds the one picked", async () => {
  const preset = [["Zeal", "z"], ["sly", "s", "style"], ["Brief", "b", "style"], ["Calm", "c", "style"], ["Able", "a"]].map(([name, text, tag]) => ({ name, text, tags: tag ? [tag] : [] }));
  for (const [sort, loose, styled] of [
    [null, ["Able", "Zeal"], ["Brief", "Calm", "sly"]],
    // As stored by picking a group, when there was no other order.
    ["listed", ["Able", "Zeal"], ["Brief", "Calm", "sly"]],
    ["newest", ["Able", "Zeal"], ["Calm", "Brief", "sly"]],
  ]) {
    const ui = start();
    if (sort) ui.stored["arrange-preset"] = JSON.stringify({ sort, group: "none" });
    let menu = null;
    // The first on the page: the summary's writer is picked from another.
    ui.context.adder = (options, picked) => ((menu ??= { options, picked }), new Element("button"));
    const open = ui.window.settingsOpen("conversation:brief");
    await settled();
    ui.asked.splice(0)[0].answer({ config: { ...answer().config, preset } });
    await open;
    assert.deepEqual(Array.from(menu.options, ([, label]) => label), [...loose, "style", ...styled]);
    menu.picked(menu.options.at(-1)[0]);
    assert.equal(pick(ui.elements.page, (node) => node.tagName === "TEXTAREA").value, "s");
  }
});

test("Add a preset… offers those of the box's type and of any, and adds the one picked", async () => {
  const preset = [["Snake", "personality"], ["Council", "group"], ["Brief", "any"], ["Old"]].map(([name, kind]) => ({ name, text: `${name}!`, ...(kind && { kind }) }));
  const seat = { name: "Ada", agent: "claude", voice: "af_heart", speed: 1, model: "", colour: [1, 2, 3], instructions: "" };
  for (const [to, offered] of [
    ["conversation:brief", ["Brief", "Council", "Old"]],
    ["prompt", ["Brief", "Council", "Old"]],
    ["cast-0", ["Brief", "Old", "Snake"]],
    ["seat-0", ["Brief", "Old", "Snake"]],
  ]) {
    const ui = start();
    const menus = [];
    ui.context.adder = (options, picked, full, title) => (menus.push({ options, picked, title }), new Element("button"));
    const open = ui.window.settingsOpen(to);
    await settled();
    ui.asked.splice(0)[0].answer({ config: { ...answer().config, instructions: "", preset, seat: [{ ...seat }] }, cast: [{ ...seat }], fixed: [], voices: ["af_heart"], max_name: 20, agents: [] });
    await open;
    const menu = menus.findLast(({ title }) => title.startsWith("Add a preset"));
    assert.ok(menu, to);
    assert.deepEqual(Array.from(menu.options, ([, label]) => label), offered, to);
    menu.picked(menu.options.at(-1)[0]);
    assert.ok(pick(ui.elements.page, (node) => node.tagName === "TEXTAREA" && node.value === `${offered.at(-1)}!`), to);
  }
});

test("Add a preset… shows a preset's text while it is pointed at", async () => {
  const ui = start();
  const peeked = [];
  Object.assign(ui.context, { addEventListener() {}, innerHeight: 800, innerWidth: 1200, peek: (item, text) => peeked.push([item.children.at(-1), text]), requestAnimationFrame() {} });
  const open = ui.window.settingsOpen("conversation:brief");
  await settled();
  const preset = [["Brief", "Short."], ["Empty", ""], ["Loud", "Shout.", "style"]].map(([name, text, ...tags]) => ({ name, text, tags }));
  ui.asked.splice(0)[0].answer({ config: { ...answer().config, preset } });
  await open;
  const button = pick(ui.elements.page, (node) => node.title?.startsWith("Add a preset"));
  button.getBoundingClientRect = () => ({ left: 0, top: 0, bottom: 20, width: 100 });
  button.onclick();
  assert.deepEqual(peeked, [["Brief", "Short."], ["Loud", "Shout."]], "not a heading, nor one without a text");
});

test("a preset's type is picked on its page and shown in the list, and a snippet has none", async () => {
  const kept = () => [{ name: "Snake", text: "x" }];
  const page = async (to) => {
    const ui = start();
    const open = ui.window.settingsOpen(to);
    await settled();
    ui.asked.splice(0)[0].answer({ config: { ...answer().config, preset: kept(), snippet: kept() } });
    await open;
    return ui;
  };
  const select = (ui) => pick(ui.elements.page, (node) => node.tagName === "SELECT");
  assert.equal(select(await page("snippet-0")), undefined);
  const ui = await page("preset-0");
  select(ui).value = "personality";
  select(ui).onchange();
  ui.window.settingsClose();
  await settled();
  const [, { config }] = ui.said.findLast(([command]) => command === "apply_settings");
  assert.equal(config.preset[0].kind, "personality");
});

test("a list is narrowed by any number of tags, and shows only those picked over it", async () => {
  const ui = start();
  let menu = null;
  ui.context.adder = (options, pick, ...rest) => ((menu = { options, pick, many: rest.at(-1) }), new Element("button"));
  const open = ui.window.settingsOpen("presets");
  await settled();
  const preset = [["One", "Style", "short"], ["Two", "style"], ["Three", "other"]].map(([name, ...tags]) => ({ name, text: "x", tags }));
  ui.asked.splice(0)[0].answer({ config: { ...answer().config, preset } });
  await open;
  const names = () => preset.map(({ name }) => name).filter((name) => pick(ui.elements.page, (node) => node.ariaLabel === `Edit ${name}`));
  const over = (tag) => pick(ui.elements.page, (node) => node.title === `Stop filtering by ${tag}`);
  assert.deepEqual(Array.from(menu.options, ([key]) => key), ["other", "short", "style"]);
  assert.deepEqual(names(), ["One", "Two", "Three"]);
  assert.ok(!over("Style"));
  menu.pick("style");
  assert.deepEqual(names(), ["One", "Two"]);
  assert.ok(menu.many.has("style") && over("Style") && !over("short"));
  menu.pick("short");
  assert.deepEqual(names(), ["One"]);
  menu.pick("other");
  assert.deepEqual(names(), []);
  assert.ok(holds(ui.elements.page, "Nothing has all of these tags."));
  over("other").onclick();
  over("short").onclick();
  over("Style").onclick();
  assert.deepEqual(names(), ["One", "Two", "Three"]);
});

test("a preset is duplicated under a name of its own, last, and its copy opens", async () => {
  const ui = start();
  const open = ui.window.settingsOpen("presets");
  await settled();
  const { config } = answer();
  ui.asked.splice(0)[0].answer({ config: { ...config, preset: [{ name: "Debate", text: "Argue.", tags: ["style"] }, { name: "Brief", text: "Short." }] } });
  await open;
  const copy = (what) => pick(ui.elements.page, (node) => node.title === `A copy of ${what} to change`).onclick();
  const name = () => pick(ui.elements.page, (node) => node.tagName === "INPUT").value;
  copy("Debate");
  shows(ui, "app", "preset-2");
  assert.equal(name(), "Debate (copy)");
  assert.equal(pick(ui.elements.page, (node) => node.tagName === "TEXTAREA").value, "Argue.");
  copy("Debate (copy)");
  shows(ui, "app", "preset-3");
  assert.equal(name(), "Debate (copy 2)");
});

/// Every ? under `node`.
const helps = (node) => (node.children ?? []).flatMap((child) => (child.className === "help" ? [child] : helps(child)));

test("what a page is about is behind its ?, not on the page", async () => {
  const ui = start();
  await opened(ui, "conversation:projects");
  const [mark] = helps(ui.elements.page);
  assert.equal(mark.ariaLabel, "Help: Projects");
  assert.match(mark.about, /cannot change them.*once you press Run/);
  assert.ok(!holds(ui.elements.page, "cannot change them"));
  assert.ok(holds(ui.elements.page, "No projects yet."), "what there is stays in sight");
});

/// The settings the Workspace page shows, as shipped.
const WORKSPACE = () => ({
  workspace: { editor: "right", tree: "right", terminal: "right" },
  files: { ignored: true, colours: true, rows: "normal", open_projects: true },
  editor: { wrap: false, line_numbers: true, tabs: false, indent: 4, detect_indent: true },
  terminal: { shell: "", args: [], close_on_switch: true, scrollback: 5000, cursor: "block", blink: true, copy_on_select: false },
});

test("every setting of the Workspace page is there, and saved as it is set", async () => {
  const ui = start();
  const open = ui.window.settingsOpen("workspace");
  await settled();
  ui.asked.splice(0)[0].answer({ config: { ...answer().config, ...WORKSPACE() } });
  await open;
  const all = (node) => (node.children ?? []).flatMap((child) => [child, ...all(child)]);
  const page = () => all(ui.elements.page);
  const tabs = () => page().filter((e) => e.role === "tab");
  assert.equal(tabs().length, 3);
  // Each tab: where the part sits, its list and its slider. The last one's shell comes after.
  [["At the editor's far side", "roomy"], ["Left of the conversation", "tabs", 2], ["Under both", "bar", 900]].forEach(([place, picked, slid], at) => {
    tabs()[at].onclick();
    // Drawn again after each: what is ticked, picked or clicked is found anew.
    page().find((e) => e.title === place).onclick();
    const ticks = () => page().filter((e) => e.type === "checkbox");
    assert.equal(ticks().length, 3);
    for (let i = 0; i < 3; i++) {
      const box = ticks()[i];
      box.checked = !box.checked;
      box.onchange();
    }
    const [select, ...selects] = page().filter((e) => e.tagName === "SELECT");
    select.value = picked;
    select.onchange();
    const sliders = page().filter((e) => e.type === "range");
    assert.deepEqual([selects.length, sliders.length], [0, slid ? 1 : 0]);
    if (!slid) return;
    sliders[0].value = slid;
    sliders[0].oninput();
  });
  const shell = page().find((e) => e.type === "text");
  const args = page().find((e) => e.tagName === "TEXTAREA");
  assert.equal(args.disabled, true, "arguments belong to a shell of one's own");
  shell.value = "bash.exe";
  shell.oninput();
  assert.equal(args.disabled, false);
  args.value = "--login\n\n-i";
  args.oninput();
  await new Promise((done) => setTimeout(done, 1200));
  const { config } = ui.said.filter(([command]) => command === "apply_settings").at(-1)[1];
  const { workspace, files, editor, terminal } = JSON.parse(JSON.stringify(config));
  assert.deepEqual(
    { workspace, files, editor, terminal },
    {
      workspace: { editor: "left", tree: "edge", terminal: "wide" },
      files: { ignored: false, colours: false, rows: "roomy", open_projects: false },
      editor: { wrap: true, line_numbers: false, tabs: true, indent: 2, detect_indent: false },
      terminal: { shell: "bash.exe", args: ["--login", "-i"], close_on_switch: false, scrollback: 900, cursor: "bar", blink: false, copy_on_select: true },
    },
  );
});

test("the drawings of the layouts hold every part once, in whole blocks", async () => {
  const all = (node) => (node.children ?? []).flatMap((child) => [child, ...all(child)]);
  for (const editor of ["right", "left"])
    for (const tree of ["right", "edge", "left"])
      for (const terminal of ["right", "bottom", "wide"]) {
        const ui = start();
        const open = ui.window.settingsOpen("workspace");
        await settled();
        ui.asked.splice(0)[0].answer({ config: { ...answer().config, ...WORKSPACE(), workspace: { editor, tree, terminal } } });
        await open;
        // The Editor's card that is on: the layout as it is set.
        const card = all(ui.elements.page).find((e) => e.className === "layout on");
        const { gridTemplateAreas } = card.children[0].style;
        const rows = [...gridTemplateAreas.matchAll(/"([^"]+)"/g)].map(([, row]) => row.split(" "));
        for (const part of ["list", "talk", "entry", "files", "editor", "terms"]) {
          const cells = rows.flatMap((row, y) => row.flatMap((name, x) => (name === part ? [[x, y]] : [])));
          const span = (i) => Math.max(...cells.map((c) => c[i])) - Math.min(...cells.map((c) => c[i])) + 1;
          assert.equal(cells.length, span(0) * span(1), `${part} in ${editor} ${tree} ${terminal}`);
        }
        const columns = rows[0];
        assert.equal(columns.indexOf("editor") < columns.indexOf("talk"), editor === "left");
      }
});

test("a row's hint is behind a ? after its label, or after its tick box without one", async () => {
  const ui = start();
  const open = ui.window.settingsOpen("workspace-terminal");
  await settled();
  ui.asked.splice(0)[0].answer({ config: { ...answer().config, ...WORKSPACE() } });
  await open;
  const grid = ui.elements.page.children.at(-1);
  const [, , shell, , , , bare, ticked] = grid.children; // after where terminals sit
  assert.deepEqual(helps(shell).map((mark) => mark.ariaLabel), ["Help: Shell"]);
  assert.equal(helps(bare).length, 0);
  assert.match(helps(ticked)[0].about, /^Off, terminals stay open/);
});

test("Select all ticks every part of an export that is there, and never the keys", async () => {
  for (const scenarios of [true, false]) {
    const ui = start();
    const open = ui.window.settingsOpen("transfer");
    await settled();
    const { config } = answer();
    ui.asked.splice(0)[0].answer({ config: { ...config, plugins: { ...config.plugins, scenarios } } });
    await open;
    const ticks = (node) => (node.children ?? []).flatMap((each) => (each.children?.[0]?.type === "checkbox" ? [[each.children[1], each.children[0]]] : ticks(each)));
    const box = (label) => Object.fromEntries(ticks(ui.elements.page))[label];
    const set = (label, on) => ((box(label).checked = on), box(label).onchange());
    const parts = ["Conversations", "Instruction presets", "Message snippets", "Agents", "Servers", "Connectors", "Other settings"];
    if (scenarios) parts.push("Scenarios");
    else assert.equal(box("Scenarios"), undefined);
    const all = (on) => parts.every((label) => box(label).checked === on);

    assert.equal(box("Select all").checked, false);
    set("Select all", true);
    assert.ok(all(true) && box("Select all").checked);
    assert.equal(box("Include keys").checked, false);
    set("Include keys", true);
    set("Agents", false);
    assert.equal(box("Select all").checked, false, "one part is left out");
    set("Agents", true);
    assert.equal(box("Select all").checked, true);
    set("Select all", false);
    assert.ok(all(false));
    assert.equal(box("Include keys").checked, true);
  }
});

/// Answer whatever is read until nothing more is.
async function answered(ui) {
  while (ui.asked.length) {
    for (const each of ui.asked.splice(0)) each.answer();
    await settled();
  }
}

/// Import/Export open, with something under way there: picking files, importing or restoring.
const UNDER_WAY = {
  "picking files": async (ui) => {
    await press(ui, "Choose files…");
    return () => ui.held.import_pick({ settings: 1 });
  },
  "an import": async (ui) => {
    await press(ui, "Choose files…");
    ui.held.import_pick({ settings: 1 });
    await settled();
    await press(ui, "Import");
    return () => ui.held.import_take("Added.");
  },
  "restoring defaults": async (ui) => {
    await press(ui, "Restore defaults");
    // The first press only asks.
    const find = (node) => (node.textContent === "Restore all?" ? node : (node.children ?? []).map(find).find(Boolean));
    find(ui.elements.page).onclick();
    await settled();
    return () => ui.held.default_settings(answer().config);
  },
};

for (const [name, begin] of Object.entries(UNDER_WAY)) {
  test(`closed during ${name}, the settings stay closed and open again`, async () => {
    const ui = start();
    await opened(ui, "transfer");
    const finish = await begin(ui);
    ui.window.settingsClose();
    await answered(ui);
    finish();
    await settled();
    await answered(ui);
    assert.equal(ui.window.settingsClose(), false, "nothing is open to close");
    assert.equal(ui.elements.settings.hidden, true);
    await opened(ui, "about");
    shows(ui, "app", "about");
  });

  test(`left for the conversation's during ${name}, its page stays`, async () => {
    const ui = start();
    await opened(ui, "transfer");
    const finish = await begin(ui);
    await opened(ui, "conversation:projects");
    finish();
    await settled();
    await answered(ui);
    shows(ui, "conversation", "projects");
  });
}

test("closed while an import's settings are read, they stay closed", async () => {
  const ui = start();
  await opened(ui, "transfer");
  (await UNDER_WAY["an import"](ui))();
  await settled();
  const [read] = ui.asked.splice(0);
  ui.window.settingsClose();
  await answered(ui);
  read.answer();
  await settled();
  assert.equal(ui.window.settingsClose(), false);
  await opened(ui, "about");
  shows(ui, "app", "about");
});

test("an import finished after the settings were opened again is read into them", async () => {
  const ui = start();
  await opened(ui, "transfer");
  const finish = await UNDER_WAY["an import"](ui);
  ui.window.settingsClose();
  await answered(ui);
  await opened(ui, "about");
  finish();
  await settled();
  assert.equal(ui.asked.length, 1, "or the next edit would undo the import");
  await answered(ui);
  shows(ui, "app", "about");
});

/// The versions the About page lists when the changelog is `changelog`.
async function versions(changelog) {
  const ui = start();
  const open = ui.window.settingsOpen("about");
  await settled();
  for (const each of ui.asked.splice(0)) each.answer({ changelog });
  await open;
  const news = ui.elements.page.children.find((node) => node.className === "news");
  assert.equal(news.hidden, true, "hidden until asked for");
  const about = ui.elements.page.children.find((node) => node.className === "about");
  const button = about.children.at(-1).children.find((node) => node.children.includes("Changelog"));
  button.onclick();
  assert.equal(news.hidden, false, "shown by the button");
  return news.children.map(({ open, children: [summary, body] }) => {
    const [name, date] = summary.children;
    return { name, date: date.children[0], text: body.innerHTML, open };
  });
}

test("closed, both volumes go back to what is saved", async () => {
  const ui = start();
  await opened(ui, "general");
  ui.window.settingsClose();
  await settled();
  for (const each of ui.asked.splice(0)) each.answer();
  await settled();
  const sent = ui.said.filter(([command]) => command === "set_volumes").map(([, volumes]) => ({ ...volumes }));
  assert.deepEqual(sent, [{ voices: 100, sounds: 80 }]);
});

test("what goes for every conversation is under Turns & limits, not under Call", async () => {
  // Every text on the page shown.
  const words = (node) => (typeof node === "string" ? [node] : (node?.children ?? []).flatMap(words));
  const config = { ...answer().config, hotkeys: { cut: "", mute: "", talk: "" }, stt: { languages: ["en"] } };
  const on = async (page) => {
    const ui = start();
    const open = ui.window.settingsOpen(page);
    await settled();
    for (const each of ui.asked.splice(0)) each.answer({ config });
    await open;
    shows(ui, "app", page);
    return words(ui.elements.page);
  };
  const [turns, call] = [await on("turns"), await on("call")];
  const moved = ["Go on until tagged", "Next to speak", "Fair rotation", "Whispers", "Reply cap", "Seats in a conversation", "Give up on a reply after"];
  for (const name of [...moved, "Previous conversations", "Add a space after a tag you pick", "Empty conversations"]) assert.ok(turns.includes(name), `${name} is under Turns & limits`);
  for (const name of moved) assert.ok(!call.includes(name), `${name} is not under Call`);
  for (const name of ["Call volume", "App sounds", "Mic threshold"]) assert.ok(call.includes(name), `${name} is under Call`);
});

test("each setting is on the page of what it is about", async () => {
  const words = (node) => (typeof node === "string" ? [node] : (node?.children ?? []).flatMap(words));
  const plugin = { id: "handoff", name: "Code hand-off", about: "", icon: "lucide/x", tags: [], features: [], tools: [], version: "1", since: "1" };
  const on = async (page, plugins = answer().config.plugins) => {
    const ui = start();
    const open = ui.window.settingsOpen(page);
    await settled();
    for (const each of ui.asked.splice(0)) each.answer({ config: { ...answer().config, plugins }, plugins: [plugin] });
    await open;
    return { page: words(ui.elements.page), nav: words(ui.elements.nav) };
  };
  const told = ["Reply language", "Instructions"];
  const work = ["Run handed-off work", "Stop handed-off work after"];
  const turns = ["Go on until tagged", "Fair rotation", "Whispers", "Open notes", "Space after a tag"];
  for (const [page, there, not] of [
    ["general", ["Notifications", "Updates", "Versions"], [...told, "Previous conversations", "Tags"]],
    ["prompt", ["For every seat", ...told], []],
    ["conversation:prompt", [], ["For every seat", ...told]],
    ["turns", [], work],
    ["plugin-handoff", work, ["No settings of its own."]],
    ["conversation:flow", turns, []],
    ["conversation:brief", ["Character mode", "Actions", "Seats can read previous conversations"], turns],
  ]) {
    const shown = (await on(page)).page;
    for (const name of there) assert.ok(shown.includes(name), `${name} is on ${page}`);
    for (const name of not) assert.ok(!shown.includes(name), `${name} is not on ${page}`);
  }
  const { nav } = await on("general", { ...answer().config.plugins, voice: false, workspace: false });
  assert.ok(nav.includes("Sound & hotkeys") && !nav.includes("Workspace"));
  assert.ok(nav.indexOf("App") < nav.indexOf("Plugins") && nav.indexOf("Plugins") < nav.indexOf("Conversations"));
});

test("the app's settings do not open on the conversation's Turns", async () => {
  const ui = start();
  await opened(ui, "conversation:flow");
  shows(ui, "conversation", "flow");
  // The button, which names no page: they open where they were left, and that page is not theirs.
  const open = ui.elements["open-settings"].onclick();
  await settled();
  for (const each of ui.asked.splice(0)) each.answer();
  await open;
  shows(ui, "app", "general");
});

test("the changelog is read as versions, without its first lines, its links and what is empty", async () => {
  const log = `# Changelog

About it.

## [Unreleased]

## [0.2.0] - 2026-01-02

### Added

- One [link](https://example.org)

## [0.1.0] - 2026-01-01

- Two

[Unreleased]: https://example.org/a
[0.2.0]: https://example.org/b
`;
  const expected = [
    { name: "0.2.0", date: "2026-01-02", text: "### Added\n\n- One [link](https://example.org)", open: true },
    { name: "0.1.0", date: "2026-01-01", text: "- Two", open: false },
  ];
  assert.deepEqual(await versions(log), expected);
  assert.deepEqual(await versions(log.replaceAll("\n", "\r\n")), expected);
  const [first] = await versions(log.replace("## [Unreleased]\n", "## [Unreleased]\n\n- Three\n"));
  assert.deepEqual(first, { name: "Unreleased", date: "", text: "- Three", open: true });
});

test("the app's own dependencies are read, and shown in place of the changelog", async () => {
  const doc = fs.readFileSync(path.join(__dirname, "../../docs/dependencies.md"), "utf8");
  const ui = start();
  const open = ui.window.settingsOpen("about");
  await settled();
  for (const each of ui.asked.splice(0)) each.answer({ dependencies: doc });
  await open;
  const [news, uses] = ui.elements.page.children.filter((node) => node.className === "news");
  const links = ui.elements.page.children.find((node) => node.className === "about").children.at(-1).children;
  const press = (label) => links.find((node) => node.children.includes(label)).onclick();
  const hidden = () => [news.hidden, uses.hidden];
  assert.deepEqual(hidden(), [true, true]);
  press("Changelog");
  assert.deepEqual(hidden(), [false, true]);
  press("Dependencies");
  assert.deepEqual(hidden(), [true, false]);
  press("Dependencies");
  assert.deepEqual(hidden(), [true, true]);

  const read = uses.children.map(({ children: [summary, body] }) => [summary.children[0], body.innerHTML]);
  assert.deepEqual(read.map(([name]) => name), ["Rust crates", "The page", "The Android app", "Models", "Programs the app runs", "Build tools"]);
  const [crates] = read.map(([, text]) => text);
  assert.match(crates, /^\| `anyhow` \| .*\|$/m, "a table keeps its rows");
  assert.match(crates, /`option-ext` [\d.]+, `selectors` [\d.]+$/m, "a wrapped line is one again");
  assert.match(crates, /\n- CDLA/, "a list keeps its items");
});

test("every version of the app's own changelog is read", async () => {
  const log = fs.readFileSync(path.join(__dirname, "../../CHANGELOG.md"), "utf8");
  const read = (await versions(log)).filter(({ name }) => name !== "Unreleased");
  assert.equal(read.length, log.match(/^## \[\d/gm).length);
  for (const { name, date } of read) assert.match(`${name} ${date}`, /^\d+\.\d+\.\d+ \d{4}-\d\d-\d\d$/);
});

/// Every element of a page there is one like.
const all = (node, is) => (node?.children ?? []).flatMap((child) => [...(is(child) ? [child] : []), ...all(child, is)]);

test("a wording of one's own is kept until it is the app's again", async () => {
  const ui = start();
  await opened(ui, "prompt");
  // The first is the instructions for every seat.
  const [, links, notes] = all(ui.elements.page, (node) => node.tagName === "TEXTAREA");
  assert.equal(links.value, "Links: as {human} sees them.");
  const warnings = () => all(ui.elements.page, (node) => node.className === "bad").map((node) => node.textContent);
  notes.value = "Remember things.";
  notes.oninput();
  assert.match(warnings()[1], /<note>/);
  assert.equal(warnings()[0], "");
  notes.value = "Notes: in <note>.";
  notes.oninput();
  assert.equal(warnings()[1], "");
});

test("a conversation's wording is sent when its box is left, and can be the app's or the settings'", async () => {
  const ui = start();
  ui.view.wordings = { notes: null };
  await opened(ui, "conversation:prompt");
  const [links, notes] = all(ui.elements.page, (node) => node.tagName === "SELECT");
  assert.deepEqual([links.value, notes.value], ["settings", "app"]);
  links.value = "own";
  links.onchange();
  const [box] = all(ui.elements.page, (node) => node.tagName === "TEXTAREA");
  box.value = "No links.";
  box.oninput();
  box.onblur();
  notes.value = "settings";
  notes.onchange();
  const sent = ui.said.filter(([command]) => command === "set_wording").map(([, args]) => ({ ...args }));
  assert.deepEqual(sent, [
    { key: "links", whose: "own", text: "Links: as {human} sees them." },
    { key: "links", whose: "own", text: "No links." },
    { key: "notes", whose: "settings", text: "" },
  ]);
});

/// The settings open on Prompt, with a few of their values, and what a phone made of them.
async function changedElsewhere(change, before = () => {}) {
  const ui = start();
  const config = { ...answer().config, reply_language: "English", instructions: "", about: "Me", reply_cap: 5, seat: [{ name: "Ada", model: "a", speed: 1 }] };
  const open = ui.window.settingsOpen("prompt");
  await settled();
  const draft = structuredClone(config); // what the settings edit from here on
  ui.asked.shift().answer({ config: draft });
  await open;
  before(ui, draft);
  const done = ui.window.settingsChanged();
  await settled();
  const theirs = structuredClone(config);
  change(theirs);
  ui.asked.shift().answer({ config: theirs });
  await done;
  return { ui, draft };
}

test("what a phone changes is taken over by the settings open here, in place", async () => {
  const { draft } = await changedElsewhere((theirs) => ((theirs.about = "Us"), (theirs.seat[0].model = "b")));
  assert.deepEqual([draft.about, draft.seat[0].model, draft.reply_cap], ["Us", "b", 5]);
});

test("what is being edited here stays, and what a phone changed beside it is not written back", async () => {
  let seat;
  const { ui, draft } = await changedElsewhere(
    (theirs) => ((theirs.about = "Us"), (theirs.reply_cap = 9), (theirs.seat[0].speed = 2), (theirs.seat[0].model = "b")),
    (ui, draft) => ((seat = draft.seat[0]), (draft.about = "I"), (seat.model = "c")),
  );
  assert.equal(draft.seat[0], seat, "its page writes to the same seat");
  assert.deepEqual([draft.about, draft.reply_cap, seat.speed, seat.model], ["I", 9, 2, "c"]);
  const [language] = all(ui.elements.page, (node) => node.tagName === "INPUT" && node.value === "English");
  language.value = "Norwegian";
  language.oninput();
  ui.window.settingsClose();
  await settled();
  const sent = ui.said.filter(([command]) => command === "apply_settings").at(-1)[1].config;
  assert.deepEqual([sent.reply_language, sent.about, sent.reply_cap, sent.seat[0].speed, sent.seat[0].model], ["Norwegian", "I", 9, 2, "c"]);
});

test("a preset added on a phone is there, and an edited list is left as it is", async () => {
  const added = (theirs) => theirs.preset.push({ name: "New", text: "x" });
  assert.equal((await changedElsewhere(added)).draft.preset.length, 1);
  const edited = await changedElsewhere(added, (ui, draft) => draft.preset.push({ name: "Mine", text: "" }, { name: "Two", text: "" }));
  assert.deepEqual([...edited.draft.preset.map(({ name }) => name)], ["Mine", "Two"]);
});

test("a box being typed in is not drawn over by a phone's change", async () => {
  const drawn = [];
  const { ui } = await changedElsewhere(
    (theirs) => (theirs.about = "Us"),
    (ui) => {
      ui.document.activeElement = Object.assign(new Element("textarea"), { type: "textarea" });
      ui.elements.page.contains = () => true;
      drawn.push(ui.elements.page.drawn);
    },
  );
  assert.equal(ui.elements.page.drawn, drawn[0]);
  ui.document.activeElement = ui.document.body;
  ui.elements.page.contains = () => false;
  ui.elements.page.left();
  await new Promise((done) => setTimeout(done, 5));
  assert.ok(ui.elements.page.drawn > drawn[0]);
});

test("a conversation's wording that is still being typed is sent when its settings are closed", async () => {
  const ui = start();
  await opened(ui, "conversation:prompt");
  const [links] = all(ui.elements.page, (node) => node.tagName === "SELECT");
  links.value = "own";
  links.onchange();
  const [box] = all(ui.elements.page, (node) => node.tagName === "TEXTAREA");
  box.value = "No links.";
  box.oninput();
  const sent = () => ui.said.filter(([command, args]) => command === "set_wording" && args.text === "No links.").length;
  assert.equal(sent(), 0);
  ui.window.settingsClose();
  assert.equal(sent(), 1);
  // Once: leaving the box after that sends nothing more.
  box.onblur();
  assert.equal(sent(), 1);
});

test("the About page shows how far an update is, with the button for the next step", async () => {
  const ui = start();
  ui.elements.updates = new Element("div");
  ui.document.body.append = (...notes) => notes.forEach((note) => note.id && (ui.elements[note.id] = note));
  ui.document.body.appendChild = (note) => (ui.elements[note.id] = note);
  Object.assign(ui.elements, { typed: Object.assign(new Element("textarea"), { value: "half a" }) });
  ui.context.drafts = { any: () => false };
  ui.context.setTimeout = () => 0; // the toast stays: nothing waits for it to go
  ui.held.update_restart = null; // not answered
  const buttons = () => ui.elements.updates.children.filter((node) => node.tagName === "BUTTON");
  const steps = [
    [{ is: "idle" }, "Check for updates", "update_check"],
    [{ is: "failed", why: "timed out" }, "Try again", "update_check"],
    [{ is: "found", version: "9.0.0", notes: "- New", unasked: true }, "Update to 9.0.0", "update_install"],
    [{ is: "ready", version: "9.0.0" }, "Restart now", "update_restart"],
  ];
  for (const [status, label, command] of steps) {
    ui.window.updateChanged(status);
    assert.equal(buttons().length, 1);
    assert.equal(buttons()[0].children.at(-1), label);
    ui.said.length = 0;
    buttons()[0].onclick();
    assert.equal(ui.said[0][0], command);
    assert.ok(!JSON.stringify(ui.said[0][1] ?? {}).includes("9.0.0"), "the page names no version");
  }
  assert.deepEqual({ ...ui.said[0][1] }, { typed: true, sure: false });
  assert.equal(ui.stored["told-of"], "9.0.0");
  ui.window.updateChanged({ is: "downloading", version: "9.0.0", percent: 40 });
  assert.equal(buttons().length, 0);
});

test("a click on the note of a new version opens About", async () => {
  const ui = start();
  ui.document.body.appendChild = (note) => (ui.elements[note.id] = note);
  ui.context.setTimeout = () => 0; // the toast stays
  ui.window.updateChanged({ is: "found", version: "9.0.0", notes: "- New", unasked: true });
  ui.elements.toasts.children[0].onclick();
  await settled();
  for (const each of ui.asked.splice(0)) each.answer();
  await settled();
  shows(ui, "app", "about");
});

test("which versions to update to is picked on the General page", async () => {
  const ui = start();
  await opened(ui, "general");
  const [versions] = all(ui.elements.page, (node) => node.tagName === "SELECT" && holds(node, "Development builds"));
  versions.value = "dev";
  versions.onchange();
  ui.window.settingsClose();
  await settled();
  const sent = ui.said.filter(([command]) => command === "apply_settings").at(-1);
  assert.equal(sent[1].config.update_channel, "dev");
});

test("a late answer on updates does not take back what the app has told since", () => {
  // Failed, when nobody asked, is told as idle: that counts as told too.
  for (const told of ["newest", "idle"]) {
    const ui = start();
    const shown = () => ui.elements.updates.children.at(-1).children.at(-1);
    ui.elements.updates = new Element();
    ui.window.updateAnswered({ is: "checking" });
    assert.equal(shown(), "Checking…", "with nothing told, the answer is shown");

    const late = start();
    late.elements.updates = new Element();
    late.window.updateChanged({ is: told });
    late.window.updateAnswered({ is: "checking" });
    assert.notEqual(late.elements.updates.children.at(-1).children.at(-1), "Checking…");
  }
});

test("a phone that asks for the keys is asked about once, and answered by its number", async () => {
  const ui = start();
  const now = { waiting: null, keys: [4, "Pixel"] };
  const [asked, sent] = [[], []];
  let gone = 0;
  ui.context.invoke = async (command, args) => {
    if (command === "phones") return { on: true, phones: [], link: null, waiting: now.waiting };
    if (command === "phone_keys_asked") return now.keys;
    sent.push([command, args.number, args.yes]);
  };
  ui.context.ask = (text, buttons) => asked.push({ text, buttons });
  ui.context.unask = () => (gone += 1);
  const changed = () => ui.window.phonesChanged();
  await changed();
  await changed();
  assert.equal(asked.length, 1);
  assert.match(asked[0].text, /keys.*Pixel/);
  assert.equal(asked[0].buttons.at(-1)[0], "No", "what Enter presses");
  asked[0].buttons[0][1]();
  assert.deepEqual(sent, [["phone_keys", 4, true]]);
  // Another question, which goes unanswered.
  now.keys = [5, "Pixel"];
  await changed();
  assert.equal(asked.length, 2);
  now.keys = null;
  await changed();
  assert.equal(gone, 1);
});

test("a summary typed over is left alone while it is written on, and saved with what it stands in for", async () => {
  const ui = start();
  ui.context.toast = () => {};
  const { view } = ui;
  const summary = { on: true, by: "Ada", text: "Kim sails.", covers: 9, edited: false, writing: false, wrong: null, needed: true };
  Object.assign(view, { key: 7, summary, templates: [["Ada", [1, 2, 3], "claude"]] });
  await opened(ui, "conversation:brief");
  const box = pick(ui.elements.page, (node) => node.ariaLabel === "Summary");
  const seen = (now) => (Object.assign(view, { summary: { ...view.summary, ...now } }), ui.window.settingsSeen(view));
  const sent = () => ui.said.filter(([command]) => command === "edit_summary").map(([, what]) => ({ ...what }));
  assert.equal(box.value, "Kim sails.");
  seen({ text: "Kim sails far." });
  assert.equal(box.value, "Kim sails far.", "nobody was typing");
  box.onblur();
  assert.equal(sent().length, 0, "nothing was typed");
  box.value = "Kim rows.";
  box.oninput();
  seen({ text: "Kim sails farther." });
  assert.equal(box.value, "Kim rows.");
  // Another conversation's is not put in this box.
  ui.window.settingsSeen({ ...view, key: 8, summary: { ...summary, text: "Other." } });
  assert.equal(box.value, "Kim rows.");
  box.onblur();
  await settled();
  assert.deepEqual(sent(), [{ key: 7, was: "Kim sails far.", text: "Kim rows." }]);
  // Left with something typed, it is saved too, once.
  box.value = "Kim swims.";
  box.oninput();
  ui.window.settingsClose();
  await settled();
  assert.deepEqual(sent().slice(1).map(({ text }) => text), ["Kim swims."]);
});

test("the words that are filled in are coloured in an instructions box, and no others", async () => {
  const ui = start();
  await opened(ui, "prompt");
  const under = () => pick(ui.elements.page, (node) => node.className === "under");
  const [box] = all(ui.elements.page, (node) => node.tagName === "TEXTAREA");
  box.value = "You are Dr. {me}, not {nme}, {search} or [name].\n{human}{{others}";
  box.paint();
  const coloured = under().children.filter((piece) => piece.tagName === "SPAN").map((piece) => piece.children[0]);
  assert.deepEqual(coloured, ["{me}", "{human}", "{others}"]);
  const drawn = under().children.map((piece) => piece.children?.[0] ?? piece).join("");
  assert.equal(drawn, `${box.value}\u200b`, "the text itself is all there");
});

test("the words the page colours are those the app fills in", () => {
  const read = (file) => fs.readFileSync(path.join(__dirname, "../..", file), "utf8");
  const filled = read("src/prompt.rs").match(/IN_INSTRUCTIONS: \[&str; \d+\] = \[([^\]]+)\]/)[1].match(/\w+/g);
  const told = read("tauri/ui/settings.js").match(/const FILLED_HERE = "(.+)";/)[1].match(/\{\w+\}/g);
  assert.deepEqual(told.map((word) => word.slice(1, -1)).sort(), filled.sort());
});

const STRIP = (node) => node.className === "source";
/// The conversation's settings on `to`, for one from a scenario with these texts in its files now.
async function fromScenario(to, texts) {
  const ui = start();
  const seat = { name: "Dr Vera", agent: "claude", voice: "af_heart", speed: 1, model: "", colour: [1, 2, 3], instructions: "Say mm-hm." };
  ui.view.cast = [["Dr Vera"]];
  ui.view.character = true;
  ui.view.brief = "A session.";
  ui.sources.now = { id: "Therapy", title: "Couple's Therapy", problem: "", texts: texts && { brief: "A session.", seats: [["Vera", "Say mm-hm."]], new: [], lost: [], ...texts } };
  const open = ui.window.settingsOpen(to);
  await settled();
  ui.asked.splice(0)[0].answer({ cast: [seat], fixed: [], voices: ["af_heart"], max_name: 20, agents: [] });
  await open;
  await settled();
  const words = (node) => (typeof node === "string" ? node : (node.children ?? []).map(words).join(""));
  return { ui, told: () => words(pick(ui.elements.page, STRIP)), words };
}

test("a conversation from a scenario says so on each page with its texts, and whether they are the same", async () => {
  for (const [to, same, other] of [
    ["conversation:people", "Every text here is as in the scenario.", "Not as in the scenario: Dr Vera (Vera in the scenario)."],
    ["seat:Dr Vera", "The instructions here are as in the scenario.", "The instructions here are not as in the scenario."],
    ["conversation:brief", "The instructions here are as in the scenario.", null],
  ]) {
    const { told } = await fromScenario(to, {});
    assert.ok(told().includes("From the scenario Couple's Therapy") && told().includes(same), told());
    const changed = await fromScenario(to, { seats: [["Vera", "Vary how you begin."]] });
    assert.ok(changed.told().includes(other ?? same), changed.told());
  }
  const { told } = await fromScenario("conversation:people", { new: ["Ward"], lost: ["Dark"] });
  assert.ok(told().includes("New in the scenario, not here: Ward.") && told().includes("No longer in the scenario: Dark."));
});

test("updating from the scenario shows both texts first and replaces only those ticked", async () => {
  const { ui, words } = await fromScenario("conversation:people", { brief: "A long session.", seats: [["Vera", "Vary how you begin."]] });
  const sent = (name) => ui.said.filter(([command]) => command === name).map(([, args]) => args);
  await press(ui, "Update from the scenario…");
  const box = ui.document.body.children.at(-1);
  for (const text of ["Say mm-hm.", "Vary how you begin.", "A session.", "A long session."]) assert.ok(words(box).includes(text), text);
  assert.deepEqual([sent("set_brief"), sent("edit_seats")], [[], []], "nothing is changed before it is said");
  const ticks = all(box, (node) => node.type === "checkbox");
  assert.equal(ticks.length, 2);
  ticks[0].checked = false;
  all(box, (node) => node.tagName === "BUTTON" && node.children.includes("Replace"))[0].onclick();
  await new Promise((done) => setTimeout(done, 1200));
  assert.deepEqual(sent("set_brief"), []);
  assert.equal(sent("edit_seats").at(-1).seats[0].instructions, "Vary how you begin.");
  assert.deepEqual(sent("scenario_tie"), []);
});

test("an older conversation in character mode is offered a scenario, and others are told nothing", async () => {
  for (const [character, list, shown] of [[true, [{ id: "a", title: "A" }], true], [false, [{ id: "a", title: "A" }], false], [true, [], false]]) {
    const ui = start();
    ui.view.character = character;
    ui.sources.list = list;
    await opened(ui, "conversation:brief");
    await settled();
    const strip = pick(ui.elements.page, STRIP);
    assert.equal(!strip.hidden, shown);
    assert.equal(holds(strip, "Started from a scenario?"), shown);
  }
});

test("a scenario that is gone is said, with nothing to update", async () => {
  const { ui, told } = await fromScenario("conversation:people", null);
  assert.ok(told().includes("The scenario cannot be read"), told());
  const button = pick(ui.elements.page, (node) => node.tagName === "BUTTON" && (node.children ?? []).includes("Update from the scenario…"));
  assert.equal(button.disabled, true);
});

test("an on/off list is green while on and red while off, also as the settings say", async () => {
  const [good, bad] = ["var(--good)", "var(--muted)"];
  for (const [now, app, colour] of [[true, false, good], [false, true, bad], [null, true, good], [null, false, bad]]) {
    const ui = start();
    Object.assign(ui.view, { fair: now, flow: now === null ? null : { until_tagged: now, next_by: "order" } });
    const open = ui.window.settingsOpen("conversation:flow");
    await settled();
    const { config } = answer();
    for (const each of ui.asked.splice(0)) each.answer({ config: { ...config, fair_rotation: app, until_tagged: app } });
    await open;
    const [until, , fair] = all(ui.elements.page, (node) => node.tagName === "SELECT");
    for (const pick of [until, fair]) {
      assert.equal(pick.style.color, colour, `${now}, with the settings ${app}`);
      assert.deepEqual(Array.from(pick.children, (option) => option.style.color), [app ? good : bad, good, bad]);
      for (const [value, after] of [["on", good], ["off", bad], ["app", app ? good : bad]]) {
        pick.value = value;
        pick.changed();
        assert.equal(pick.style.color, after);
      }
    }
  }
});
