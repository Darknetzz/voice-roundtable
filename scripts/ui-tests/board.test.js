// The board beside the messages: read, written on and kept while typed; and the lines that tell of its changes.
// Run with: node --test scripts/ui-tests/board.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const file = path.join(__dirname, "../../tauri/ui/board.js");

function node(tag, props = {}, children = []) {
  const classes = new Set((props.className ?? "").split(" ").filter(Boolean));
  return {
    tag,
    style: {},
    ...props,
    children: [...children],
    classes,
    classList: { add: (name) => classes.add(name), toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)) },
    append(...more) {
      this.children.push(...more);
    },
    replaceChildren(...now) {
      this.children = now;
    },
    get childElementCount() {
      return this.children.length;
    },
    querySelector: () => ({ focus() {} }),
  };
}

const all = (it) => (typeof it === "string" ? [] : [it, ...it.children.flatMap(all)]);
const words = (it) => (typeof it === "string" ? it : it.children.map(words).join(""));
const button = (it, name) => all(it).find((one) => one.tag === "button" && words(one).includes(name));

/// The script with just enough of the page around it. `answer` is what the commands give.
function start(answer = () => undefined) {
  const said = [];
  const toasts = [];
  const pane = node("aside", { hidden: true });
  const kept = new Map([["board-open", "1"]]);
  const el = (tag, props = {}, ...children) => node(tag, props, children);
  const context = vm.createContext({
    el,
    make: (tag, className = "", ...children) => node(tag, { className }, children),
    symbol: () => "",
    $: () => pane,
    invoke: async (command, args) => (said.push([command, JSON.parse(JSON.stringify(args))]), answer(command)),
    markdown: (text) => `<safe>${text}</safe>`,
    pluginOn: () => context.on,
    localStorage: { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, `${value}`), removeItem: (key) => kept.delete(key) },
    rgb: String,
    opens() {},
    dragged() {},
    toast: (e) => toasts.push(`${e}`),
    undo: { start() {} },
    on: true,
    view: null,
  });
  context.window = context;
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  const show = (key, text, on = true) => ((context.view = { key, board: [on, text], lines: [], edition: 4 }), context.boardPane());
  return { context, pane, said, toasts, show };
}
const settle = () => new Promise((done) => setImmediate(done));

test("the board is drawn sanitised, and not at all with the plugin off", () => {
  const { context, pane, show } = start();
  show(1, "## Plan");
  assert.equal(pane.hidden, false);
  assert.ok(all(pane).some((one) => one.innerHTML === "<safe>## Plan</safe>"));
  context.on = false;
  context.boardPane();
  assert.equal(pane.hidden, true);
  assert.equal(context.boardButtons().length, 0);
});

test("what is typed is sent with what it was typed over, and stays with its conversation", async () => {
  const { pane, said, show } = start();
  show(1, "old");
  button(pane, "Edit").onclick();
  const box = all(pane).find((one) => one.tag === "textarea");
  box.value = "mine";
  box.oninput();
  // A seat changes it, and another conversation is looked at: the text is still there.
  show(1, "a seat's");
  show(2, "other");
  assert.ok(!all(pane).some((one) => one.tag === "textarea"));
  show(1, "a seat's");
  assert.equal(all(pane).find((one) => one.tag === "textarea").value, "mine");
  button(pane, "Save").onclick();
  await settle();
  assert.deepEqual(said, [["edit_board", { key: 1, was: "old", text: "mine" }]]);
  assert.ok(!all(pane).some((one) => one.tag === "textarea"));
});

test("a text that is refused stays in its box, and says why", async () => {
  const { pane, show } = start(() => Promise.reject("changed meanwhile"));
  show(1, "old");
  button(pane, "Edit").onclick();
  button(pane, "Save").onclick();
  await settle();
  assert.equal(all(pane).find((one) => one.tag === "textarea").value, "old");
  assert.equal(all(pane).find((one) => one.role === "alert").textContent, "changed meanwhile");
});

test("a line shows what changed as text, and undoes it", async () => {
  const { context, said, show } = start(() => [["-", "<b>old</b>"], ["+", "new"]]);
  show(1, "");
  const shown = { name: "Ada", text: 'rewrote "Plan"', boarded: "made" };
  context.view.lines = [{}, shown];
  const line = context.boardLine(node("div"), shown);
  assert.match(words(line), /Ada rewrote "Plan" on the board/);
  const fold = all(line).find((one) => one.tag === "details");
  fold.open = true;
  await fold.ontoggle();
  assert.match(words(fold), /- <b>old<\/b>\n\+ new/);
  button(line, "Undo").onclick();
  assert.deepEqual(said, [["board_change", { index: 1, edition: 4 }], ["undo_board", { index: 1, edition: 4 }]]);
  for (const boarded of ["undone", "refused"]) {
    assert.equal(button(context.boardLine(node("div"), { ...shown, boarded }), "Undo"), undefined);
  }
});
