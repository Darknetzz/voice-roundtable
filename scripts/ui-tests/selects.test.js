// A select opens the app's own list (tauri/ui/dom.js), not the web view's. Run with
//   node --test scripts/ui-tests/selects.test.js

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = path.join(__dirname, "../../tauri/ui/dom.js");

/// The script on a page with one select of two groups, and the list it would open.
function page() {
  const run = {};
  const context = { Event: class { constructor(type) { this.type = type; } }, document: { addEventListener: (name, act) => (run[name] = act) } };
  context.window = context;
  vm.runInNewContext(fs.readFileSync(SOURCE, "utf8"), context, { filename: SOURCE });
  const list = { opened: 0 };
  context.listUnder = (_, given, pick, find, now, many, closed) => (Object.assign(list, { given, pick, now, closed }), () => list.opened++);
  const options = ["Claude", "GPT", "[local]"].map((textContent, index) => ({ tagName: "OPTION", index, textContent, style: { color: index ? "" : "red" } }));
  const heard = [];
  const select = {
    tagName: "SELECT", options, selectedIndex: 1, focused: 0,
    children: [{ tagName: "OPTGROUP", label: "Command line", children: options.slice(0, 2) }, { tagName: "OPTGROUP", label: "Servers", children: options.slice(2) }],
    closest: () => select,
    dispatchEvent: ({ type }) => heard.push(type),
    focus() { this.focused++; },
  };
  const fire = (name, given) => {
    const e = { target: select, prevented: false, preventDefault() { this.prevented = true; }, ...given };
    run[name](e);
    return e.prevented;
  };
  return { context, fire, heard, list, select };
}

test("a press or a key opens the app's list with the groups, and the web view's stays shut", () => {
  const { fire, list } = page();
  assert.ok(fire("mousedown", { button: 0 }));
  assert.equal(list.opened, 1);
  assert.deepEqual(Array.from(list.given(), ([index, text]) => `${index} ${text}`), ["null Command line", "0 Claude", "1 GPT", "null Servers", "2 [local]"]);
  assert.equal(list.given()[1].at(-1), "red");
  assert.ok(fire("keydown", { key: "ArrowDown" }));
  assert.equal(list.opened, 2);
  assert.ok(!fire("keydown", { key: "Tab" }) && !fire("mousedown", { button: 2 }));
  assert.equal(list.opened, 2);
});

test("what is picked is told as a change, but not what was picked already", () => {
  const { context, fire, heard, list, select } = page();
  const open = () => vm.runInContext("selecting !== null", context);
  fire("mousedown", { button: 0 });
  assert.ok(open());
  list.closed();
  assert.ok(!open() && select.focused === 1, "the focus is back on it");
  list.pick(1);
  assert.deepEqual(heard, []);
  list.pick(2);
  assert.equal(select.selectedIndex, 2);
  assert.deepEqual(heard, ["input", "change"]);
});

test("one that is off opens nothing", () => {
  const { fire, list, select } = page();
  select.disabled = true;
  fire("mousedown", { button: 0 });
  assert.equal(list.opened, 0);
});
