// What is typed and not sent stays with its conversation (tauri/ui/drafts.js). Run with
//   node --test scripts/ui-tests/drafts.test.js

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(path.join(__dirname, "../../tauri/ui/drafts.js"), "utf8");
const start = () => {
  const window = {};
  vm.runInNewContext(SOURCE, { window });
  return window.drafts;
};
const draft = (text, to = []) => ({ text, to });
const [A, B] = [{ current: 10, key: 1 }, { current: 20, key: 2 }];
// Objects from the other context have other prototypes.
const same = (got, want) => assert.equal(JSON.stringify(got), JSON.stringify(want));

test("a draft is left with its conversation and comes back, with who it is for", () => {
  const d = start();
  assert.equal(d.show(A, draft("")), null);
  same(d.show(B, draft("/me waves", ["Ada"])), draft(""));
  // Closed and opened again, it has another key.
  same(d.show({ current: 10, key: 7 }, draft("for B")), draft("/me waves", ["Ada"]));
  same(d.show(B, draft("")), draft("for B"));
  same(d.show(A, draft("")), draft(""));
});

test("the box is left alone while the conversation stays, also as it gets its number", () => {
  const d = start();
  d.show({ current: null, key: 1 }, draft(""));
  assert.equal(d.show(A, draft("typing")), null);
  assert.equal(d.show(A, draft("typing on")), null);
  d.show(B, draft("typing on"));
  same(d.show(A, draft("")), draft("typing on"));
});

test("two new conversations are not the same one", () => {
  const d = start();
  d.show({ current: null, key: 1 }, draft(""));
  same(d.show({ current: null, key: 2 }, draft("one")), draft(""));
  same(d.show({ current: null, key: 1 }, draft("two")), draft("one"));
  // Opening a saved one from a new one is not the new one being saved.
  same(d.show({ current: 20, key: 9 }, draft("one")), draft(""));
});

test("an opening lands in its own conversation, whichever comes first", () => {
  const d = start();
  d.show(A, draft(""));
  assert.equal(d.shown(B), false);
  d.file(B, draft("opening"));
  same(d.show(B, draft("/me typed before")), draft("opening"));
  assert.equal(d.shown(B), true);
  same(d.show(A, draft("opening")), draft("/me typed before"));
  // Filed before it had its number, shown once it has.
  d.file({ current: null, key: 3 }, draft("unsaved"));
  same(d.show({ current: 30, key: 3 }, draft("")), draft("unsaved"));
});

test("a draft filed before anything is shown is in the box from the start", () => {
  // As in a window made for a conversation that moved there.
  const d = start();
  d.file(A, draft("on its way", ["Ada"]));
  same(d.show(A, draft("")), draft("on its way", ["Ada"]));
  assert.equal(d.any(), false);
});

test("a deleted conversation's draft goes", () => {
  const d = start();
  d.show(A, draft(""));
  d.show(B, draft("gone"));
  d.forget(10);
  same(d.show(A, draft("")), draft(""));
});
