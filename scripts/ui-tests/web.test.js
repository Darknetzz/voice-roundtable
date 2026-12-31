// The card of a site a seat waits to open: what it says and what each button sends.
// Run with: node --test scripts/ui-tests/web.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const file = path.join(__dirname, "../../tauri/ui/web.js");

/// The page's script with just enough around it, the commands it sends and how often it drew.
function start() {
  const said = [];
  const shown = { cards: [], times: 0, replaceChildren: (...cards) => ((shown.cards = cards), shown.times++) };
  const el = (tag, props = {}, ...children) => ({ tag, children, style: {}, ...props });
  const context = vm.createContext({
    el,
    make: (tag, className, ...children) => el(tag, { className }, ...children),
    $: () => shown,
    invoke: (command, args) => (said.push([command, { ...args }]), Promise.resolve()),
    rgb: String,
    opens() {},
    toast() {},
    view: { key: 1, asks: [] },
  });
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  const draw = (asks) => ((context.view = { key: 1, asks }), context.siteCards());
  return { draw, said, shown };
}

const words = (node) => (typeof node === "string" ? node : node.children.map(words).join(""));
const buttons = (node) => (typeof node === "string" ? [] : node.tag === "button" ? [node] : node.children.flatMap(buttons));
const ASK = [7, ["Ada", [1, 2, 3], null], "example.com", "https://example.com/?q=<b>secret</b>"];

test("a card says who, which site and the whole address, as text", () => {
  const { draw, shown } = start();
  draw([ASK]);
  assert.match(words(shown.cards[0]), /Ada wants to open example\.com/);
  assert.ok(words(shown.cards[0]).includes("https://example.com/?q=<b>secret</b>"));
});

test("each button answers for that card, once", () => {
  for (const [at, choice] of [[0, "now"], [1, "always"], [2, "no"]]) {
    const { draw, said, shown } = start();
    draw([ASK]);
    const all = buttons(shown.cards[0]);
    assert.deepEqual(said, []);
    all[at].onclick();
    assert.deepEqual(said, [["answer_site", { id: 7, choice }]]);
    assert.ok(all.every((button) => button.disabled));
  }
});

test("a card stays as it is until what is asked changes", () => {
  const { draw, shown } = start();
  draw([ASK]);
  draw([[...ASK]]);
  assert.equal(shown.times, 1);
  draw([]);
  assert.deepEqual([shown.times, shown.cards.length], [2, 0]);
});
