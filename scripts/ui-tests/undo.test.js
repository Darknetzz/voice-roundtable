// Undo and redo in the page's text boxes (tauri/ui/undo.js). Run with
//   node --test scripts/ui-tests/undo.test.js

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = path.join(__dirname, "../../tauri/ui/undo.js");

/// The script on a page of its own, and a box in it that is typed in as by a user.
function page(more = {}) {
  const run = {};
  const clock = { now: 0 };
  class Event {
    constructor(type, given) {
      Object.assign(this, { type }, given);
    }
  }
  const context = { Event, InputEvent: Event, Date: { now: () => clock.now }, addEventListener: (name, act) => (run[name] = act) };
  context.window = context;
  vm.runInNewContext(fs.readFileSync(SOURCE, "utf8"), context, { filename: SOURCE });
  const heard = [];
  const box = {
    tagName: "TEXTAREA", value: "", selectionStart: 0, selectionEnd: 0, closest: () => null,
    setSelectionRange(from, to) { [this.selectionStart, this.selectionEnd] = [from, to]; },
    dispatchEvent(e) { heard.push(e.inputType ?? e.type); fire(e.type, e); },
    ...more,
  };
  const fire = (name, given = {}) => {
    const e = { target: box, prevented: false, preventDefault() { this.prevented = true; }, stopPropagation() {}, ...given, target: box };
    run[name]?.(e);
    return e;
  };
  const type = (text) => {
    for (const data of text) {
      fire("beforeinput", { inputType: "insertText", data });
      const at = box.selectionStart;
      box.value = box.value.slice(0, at) + data + box.value.slice(box.selectionEnd);
      box.setSelectionRange(at + 1, at + 1);
      fire("input", { inputType: "insertText", data });
    }
  };
  const key = (key, more = {}) => fire("keydown", { key, ctrlKey: true, ...more });
  return { box, clock, fire, heard, key, type, undo: context.undo };
}

test("words are undone one by one, and redone with either key", () => {
  const { box, fire, heard, key, type } = page();
  fire("focusin");
  type("one two");
  key("z");
  assert.equal(box.value, "one ");
  key("Z", { shiftKey: true });
  assert.equal(box.value, "one two");
  key("z");
  key("z");
  assert.equal(box.value, "");
  assert.ok(key("z").prevented, "the browser's own does not run after the last");
  key("y");
  key("y");
  key("y");
  assert.equal(box.value, "one two");
  assert.ok(heard.includes("historyUndo") && heard.includes("historyRedo"), "the page is told, so it is saved");
});

test("typing after an undo leaves nothing to redo, and a pause begins a step", () => {
  const { box, clock, fire, key, type } = page();
  fire("focusin");
  type("ab");
  clock.now = 5000;
  type("cd");
  key("z");
  assert.equal(box.value, "ab");
  type("x");
  key("y");
  assert.equal(box.value, "abx");
});

test("what the page puts in a box is undone too, also before the box was ever used", () => {
  const { box, fire, key, undo } = page({ value: "Mine." });
  undo.keep(box);
  box.value = "Mine.\nA preset.";
  fire("focusin");
  key("z");
  assert.equal(box.value, "Mine.");
  key("y");
  assert.equal(box.value, "Mine.\nA preset.");
});

test("a box that holds something else now has nothing to undo", () => {
  const { box, fire, key, type, undo } = page();
  fire("focusin");
  type("secret");
  box.value = "another conversation's";
  undo.start(box);
  key("z");
  assert.equal(box.value, "another conversation's");
});

test("a change is told as the box is left after an undo", () => {
  const { box, fire, heard, key, type } = page({ value: "old" });
  fire("focusin");
  box.setSelectionRange(3, 3);
  type(" new");
  fire("change");
  key("z");
  fire("focusout");
  assert.equal(heard.at(-1), "change");
  const told = heard.length;
  fire("focusout");
  assert.equal(heard.length, told, "once");
});

test("terminals, tick boxes and other keys are left alone", () => {
  for (const more of [{ closest: () => ({}) }, { tagName: "INPUT", type: "checkbox" }, { tagName: "DIV" }]) assert.ok(!page(more).key("z").prevented);
  for (const more of [{ altKey: true }, { ctrlKey: false }]) assert.ok(!page().key("z", more).prevented);
  assert.ok(!page().key("a").prevented);
  const { box, fire, key, type } = page();
  fire("focusin");
  type("a");
  box.readOnly = true;
  key("z");
  assert.equal(box.value, "a");
});
