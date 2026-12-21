// The card of a memory a seat proposes: whom it is for, who is sent it, and what each button does.
// Run with: node --test scripts/ui-tests/memories.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const file = path.join(__dirname, "../../tauri/ui/memories.js");

/// The page's script with just enough around it, and the commands it sends.
function start(remembers) {
  const said = [];
  const el = (tag, props = {}, ...children) => ({ tag, children, style: {}, ...props, append(...more) { this.children.push(...more); } });
  const shown = (shared, fate = "asked", name = "Ada") => ({ name, seat: name, text: "Kim <b>sings</b>.", proposed: [shared, fate] });
  const context = vm.createContext({
    el,
    make: (tag, className, ...children) => el(tag, { className }, ...children),
    invoke: (command, args) => (said.push([command, args]), Promise.resolve()),
    opens() {},
    toast() {},
    view: { remembers, lines: [] },
  });
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  const card = (line) => {
    context.view.lines = [line];
    return context.memoryCard(el("div"), line);
  };
  return { card, said, shown };
}

const words = (node) => (typeof node === "string" ? node : (node.children ?? []).map(words).join(" "));
const buttons = (node) => (typeof node === "string" ? [] : node.tag === "button" ? [node] : (node.children ?? []).flatMap(buttons));
const press = (card, name) => buttons(card).find((button) => words(button) === name).onclick();

const HERE = [["Claude", "Ollama"], [["Ada", ["Ada", "Eve"], ["Claude"]], ["Bram", [], ["Ollama"]], ["Eve", ["Ada", "Eve"], ["Claude"]]]];

test("a private memory names every seat of its agent and who is sent it, and is kept as its own", () => {
  const { card, said, shown } = start(HERE);
  const drawn = card(shown(false));
  assert.match(words(drawn), /For Ada and Eve alone\. Sent to Claude\./);
  assert.deepEqual(said, [], "nothing is kept before Keep");
  press(drawn, "Keep");
  assert.deepEqual(JSON.parse(JSON.stringify(said)), [["keep_memory", { index: 0, text: "Kim <b>sings</b>.", shared: false, pinned: true }]]);
});

test("a shared one names every provider", () => {
  const { card, shown } = start(HERE);
  assert.match(words(card(shown(true))), /For everyone\. Sent to Claude, Ollama, any other seat/);
});

test("a seat without memories of its own can only have it kept for everyone, and says so", () => {
  const { card, said, shown } = start(HERE);
  const drawn = card(shown(false, "asked", "Bram"));
  assert.match(words(drawn), /For everyone/);
  assert.equal(buttons(drawn).some((button) => words(button) === "Keep"), false);
  press(drawn, "Keep for everyone");
  assert.equal(said[0][1].shared, true);
});

test("with memories off it can only be dismissed, and one settled has no buttons", () => {
  const { card, said, shown } = start(null);
  const drawn = card(shown(true));
  assert.deepEqual(buttons(drawn).map(words), ["Dismiss"]);
  press(drawn, "Dismiss");
  assert.equal(said[0][0], "drop_memory");
  for (const fate of ["kept", "dismissed"]) assert.deepEqual(buttons(card(shown(true, fate))), []);
});
