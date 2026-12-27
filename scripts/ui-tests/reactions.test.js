// The emoji under a message and the menu one is picked from (tauri/ui/reactions.js). Run with
//   node --test scripts/ui-tests/reactions.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ui = path.join(__dirname, "../../tauri/ui");
const plain = (value) => JSON.parse(JSON.stringify(value));

function start(lines) {
  const sent = [];
  const node = (tag, props = {}, ...children) => ({
    tag,
    children,
    style: {},
    value: "",
    attributes: {},
    offsetWidth: 200,
    setAttribute(name, value) {
      this.attributes[name] = `${value}`;
    },
    append(...more) {
      this.children.push(...more);
    },
    getBoundingClientRect: () => ({ left: 10, bottom: 20 }),
    focus() {},
    ...props,
  });
  let menu = null;
  const context = vm.createContext({
    el: node,
    make: (tag, className, ...children) => node(tag, { className }, ...children),
    $: () => menu,
    innerWidth: 800,
    LINUX: false,
    menuLine: null,
    rowButton: (icon, title, act) => node("button", { icon, title, act }),
    popup: () => (menu = node("div")),
    unmenu: () => (menu = null),
    fitMenu() {},
    invoke: async (command, args) => void sent.push([command, args]),
    toast: (e) => assert.fail(`${e}`),
    view: { lines, edition: 5 },
  });
  vm.runInContext(fs.readFileSync(path.join(ui, "reactions.js"), "utf8"), context, { filename: "reactions.js" });
  return { context, sent, menu: () => menu };
}

const line = (more = {}) => ({ kind: "model", reactable: true, reactions: [], ...more });

test("the emoji on a message say how many and who, as text", () => {
  const shown = line({ reactions: [["👍", ["You", "<b>Ada</b>"], true], ["😂", ["Bo"], false]] });
  const page = start([line(), shown]);
  const [row] = page.context.reactionRow(shown);
  const [thumb, laugh] = row.children;
  assert.deepEqual([thumb.className, laugh.className], ["reaction mine", "reaction"]);
  assert.equal(thumb.title, "You, <b>Ada</b>");
  assert.equal(thumb.children[1].children[0], "2");
  assert.equal(laugh.children.length, 1, "one alone is not counted");
  laugh.onclick();
  assert.deepEqual(plain(page.sent), [["react", { index: 1, edition: 5, emoji: "😂" }]]);
  assert.equal(page.context.reactionRow(line()).length, 0);
});

test("one is picked, or typed, for the message the menu was opened on", () => {
  const lines = [line(), line({ reactions: [["👍", ["You"], true]] })];
  const page = start(lines);
  const open = () => (page.context.reactButton(lines[1])[0].act(), page.menu().children[0].children);
  assert.deepEqual(open().filter(({ className }) => className === "emoji mine").map(({ children }) => children[0]), ["👍"]);
  // Changed while it was open: the app is told what it was opened on, and refuses.
  page.context.view.edition = 6;
  page.menu().children[0].children[2].onclick();
  assert.equal(page.menu(), null);
  const other = open().at(-1);
  other.onkeydown({ key: "Enter", preventDefault() {} });
  other.value = " 🦀 ";
  other.onkeydown({ key: "Enter", preventDefault() {} });
  assert.deepEqual(plain(page.sent), [
    ["react", { index: 1, edition: 5, emoji: "😂" }],
    ["react", { index: 1, edition: 6, emoji: "🦀" }],
  ]);
});

test("what takes no reaction has no button", () => {
  const aside = line({ kind: "aside", reactable: false });
  assert.equal(start([aside]).context.reactButton(aside).length, 0);
});
