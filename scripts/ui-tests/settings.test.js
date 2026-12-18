// The settings window (tauri/ui/settings.js) opened faster than the app answers: the last one
// opened must win, whatever order the answers come in. Run with
//   node --test scripts/ui-tests/settings.test.js
// It needs Node alone: the page's own file runs against a DOM just big enough for it.

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = path.join(__dirname, "../../tauri/ui/settings.js");
const IDS = ["about", "back", "close-x", "me-settings", "nav", "open-settings", "page", "saved", "settings", "title"];

class Element {
  children = [];
  classList = { add() {}, remove() {}, toggle() {} };
  dataset = {};
  scrollTop = 0;
  style = {};
  drawn = 0;
  append(...children) {
    this.children.push(...children);
  }
  replaceChildren(...children) {
    this.children = children;
    this.drawn += 1;
  }
  addEventListener() {}
  querySelector() {
    return new Element();
  }
}

/// What the app answers to `settings`, with only what the pages opened here read.
const answer = () => ({
  config: { volume: 100, seat: [], preset: [], snippet: [], plugins: {} },
  cast: [],
  servers: [],
  connectors: [],
  plugins: [],
  build: "Voice Roundtable 0.0.0",
  built: "0",
});

/// Let everything that can go on do so.
const settled = () => new Promise((done) => setImmediate(done));

/// The page with its settings closed. Each `settings` it asks for waits in `asked`.
function start() {
  const elements = Object.fromEntries(IDS.map((id) => [id, new Element()]));
  elements.settings.hidden = elements.back.hidden = true;
  const asked = [];
  const window = {};
  const view = { current: 1, cast: [], absent: [], templates: [], connectors: [], projects: [], brief: "" };
  const invoke = (command) =>
    command === "settings"
      ? new Promise((resolve, reject) => asked.push({ answer: () => resolve(answer()), fail: () => reject(new Error("no answer")) }))
      : Promise.resolve(null);
  vm.runInNewContext(fs.readFileSync(SOURCE, "utf8"), {
    $: (id) => elements[id] ?? null,
    clearTimeout,
    console,
    document: { addEventListener() {}, createElement: () => new Element() },
    icon() {},
    invoke,
    rgb: String,
    setTimeout,
    structuredClone,
    view,
    window,
  }, { filename: SOURCE });
  return { asked, elements, view, window };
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
