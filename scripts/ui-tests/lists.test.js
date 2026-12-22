// Tags' colours and the headings of lists (tauri/ui/lists.js). Run with
//   node --test scripts/ui-tests/lists.test.js

process.env.TZ = "Europe/Oslo"; // before any date is made

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(path.join(__dirname, "../../tauri/ui/lists.js"), "utf8");
const make = (tag, className, ...children) => {
  const classes = new Set(className.split(" "));
  return { tag, classes, children, classList: classes, style: { setProperty() {} } };
};
const page = { make };
vm.runInNewContext(SOURCE, page);

test("a tag's hue goes by its name, case ignored, and is in range", () => {
  assert.equal(page.tagHue("Debate"), page.tagHue("debate"));
  for (const tag of ["", "a", "filosofi og språk", "🎲", "x".repeat(500)]) {
    const hue = page.tagHue(tag);
    assert.ok(Number.isInteger(hue) && hue >= 0 && hue < 360, `${tag}: ${hue}`);
  }
});

test("common tags are told apart", () => {
  const hues = ["coding", "debate", "ethics", "group", "learning", "philosophy", "roleplay", "solo"].map(page.tagHue);
  hues.sort((a, b) => a - b);
  hues.forEach((hue, i) => assert.ok((hues[(i + 1) % hues.length] - hue + 360) % 360 >= 15, hues.join(" ")));
});

test("presets are grouped by type in a fixed order, and only they can be", () => {
  const items = [{ name: "c" }, { name: "b", kind: "personality" }, { name: "d", kind: "any" }, { name: "a", kind: "group" }];
  const groups = page.arranged(items, { sort: "name", group: "kind" }, (item) => item.name);
  assert.equal(JSON.stringify(groups.map(([label, held]) => [label, held.map(({ name }) => name).join("")])), '[["Group","a"],["Personality","b"],["Any","cd"]]');
  page.localStorage = { getItem: () => '{"group":"kind"}' };
  assert.deepEqual(["preset", "snippet", "agent"].map((kind) => page.arrangement(kind).group), ["kind", "none", "none"]);
});

test("conversations are put in their folders, case ignored, and those in none come after", () => {
  const { folders, loose } = page.foldered([{ id: 1, folder: "work" }, { id: 2, folder: null }, { id: 3, folder: "Art" }, { id: 4, folder: "Work" }]);
  const ids = (list) => list.map(({ id }) => id);
  assert.equal(JSON.stringify(folders.map(([name, inside]) => [name, ids(inside)])), '[["Art",[3]],["work",[1,4]]]');
  assert.equal(JSON.stringify(ids(loose)), "[2]");
});

test("pinned folders come before the others, case ignored, each part in its order", () => {
  const { folders } = page.foldered(["work", "Art", "Zoo", "Home"].map((folder, id) => ({ id, folder })));
  const names = (...pins) => page.pinnedFirst(folders, new Set(pins)).map(([name]) => name).join(" ");
  assert.equal(names(), "Art Home work Zoo");
  assert.equal(names("zoo", "home", "gone"), "Home Zoo Art work");
});

test("only conversations not in a folder yet are put in it, case ignored", () => {
  const list = [{ id: 1, folder: "Work" }, { id: 2, folder: null }, { id: 3, folder: "Art" }, { id: 4 }];
  const ids = (folder, items = list) => [...page.toFile(items, folder)].map(({ id }) => id);
  assert.deepEqual(ids("work"), [2, 3, 4]);
  assert.deepEqual(ids("New"), [1, 2, 3, 4]);
  assert.deepEqual(ids(""), [1, 3]);
  assert.deepEqual(ids("WORK", list.slice(0, 1)), []);
  assert.deepEqual(ids("", list.slice(1, 2)), []);
});

test("a tags box offers the tags in use that are not in it, and puts one in at a click", () => {
  const listeners = [];
  page.el = (tag, props = {}, ...children) => ({
    ...make(tag, props.className ?? "", ...children),
    replaceChildren(...now) {
      this.children = now;
    },
  });
  page.Event = class {};
  const input = { value: "work, id", addEventListener: (_, run) => listeners.push(run), dispatchEvent: () => listeners.forEach((run) => run()), focus() {} };
  const [, offer] = page.tagInput(input, () => ["Ideas", "Idle", "Work"]).children;
  const offered = () => offer.children.map((button) => button.children[0]);
  assert.deepEqual(offered(), ["Ideas", "Idle"]);
  offer.children[0].onclick();
  assert.equal(input.value, "work, Ideas, ");
  assert.deepEqual(offered(), ["Idle"]);
});

test("a heading is a badge only when it is a tag", () => {
  const items = [{ tags: ["Debate", "group"] }];
  assert.equal(page.groupHeading(null, items).length, 0);
  assert.ok(page.groupHeading("debate", items)[0].children[0].classes.has("badge"));
  assert.equal(page.groupHeading("No tag", [{}])[0].children[0], "No tag");
  assert.equal(page.groupHeading("debate", items, false)[0].children[0], "debate");
});

test("a range goes from one conversation to another either way, and is the last alone without a start", () => {
  const range = (from, to) => [...page.between([5, 3, 9, 1], from, to)];
  assert.deepEqual(range(3, 1), [3, 9, 1]);
  assert.deepEqual(range(9, 5), [5, 3, 9]);
  assert.deepEqual(range(3, 3), [3]);
  assert.deepEqual(range(7, 9), [9]);
  assert.deepEqual(range(null, 9), [9]);
  assert.deepEqual(range(3, 7), []);
});

test("tags are added and taken off, case ignored, and the others stay", () => {
  const now = (tags, add, off = []) => [...page.retagged(tags, add, new Set(off))];
  assert.deepEqual(now(["Work", "Ideas"], ["work", "New", "new"], ["ideas"]), ["Work", "New"]);
  assert.deepEqual(now([], ["a"], ["b"]), ["a"]);
  assert.deepEqual(now(["a"], ["A"], ["a"]), ["A"]);
});

/// Local time as Unix ms, the month from 1.
const at = (y, m, d, h = 0, min = 0) => new Date(y, m - 1, d, h, min).getTime();
const dates = (now, ...times) => JSON.stringify(page.dated(times.map((changed) => ({ changed })), now).map(([key, , inside]) => [key, inside.length]));

test("conversations are put under the day of their last message, by the calendar", () => {
  const now = at(2026, 12, 22, 0, 5);
  assert.equal(dates(now, at(2026, 12, 21, 23, 59), at(2026, 12, 22), at(2026, 12, 20, 23)), '[["today",1],["yesterday",1],["week",1]]');
  assert.equal(dates(now, at(2026, 12, 15), at(2026, 12, 14, 23, 59), at(2026, 11, 22), at(2026, 11, 21, 23, 59)), '[["week",1],["month",2],["2026-11",1]]');
  assert.equal(dates(now, now + 1e9), '[["today",1]]', "a clock that was ahead");
  assert.equal(dates(now), "[]");
});

test("a day of 23 or 25 hours is still one day", () => {
  // Summer time began on 29 March 2026 in Oslo and ended on 25 October.
  assert.equal(dates(at(2026, 3, 30, 0, 30), at(2026, 3, 29), at(2026, 3, 28, 23, 45)), '[["yesterday",1],["week",1]]');
  assert.equal(dates(at(2026, 10, 25, 23, 30), at(2026, 10, 25), at(2026, 10, 24, 23, 59)), '[["today",1],["yesterday",1]]');
});

test("older ones are under their month, the latest first, and the same month of two years is two", () => {
  const now = at(2026, 1, 10);
  assert.equal(dates(now, at(2024, 11, 3), at(2025, 11, 30), at(2025, 11, 1), at(2025, 12, 31)), '[["month",1],["2025-11",2],["2024-11",1]]');
  assert.match(page.dated([{ changed: at(2024, 11, 3) }], now)[0][1], /2024/);
  const items = [{ changed: at(2026, 1, 2) }, { changed: at(2026, 1, 3) }];
  assert.equal(page.dated(items, now)[0][2][0], items[1]);
});

test("conversations past the age picked are left out, but for those held on to", () => {
  const now = at(2026, 3, 31, 12);
  const older = (age, changed) => page.recent([{ changed }], age, now, () => false).older.length === 1;
  for (const [age, first] of [["week", at(2026, 3, 24)], ["month", at(2026, 2, 28)], ["quarter", at(2025, 12, 31)], ["year", at(2025, 3, 31)]]) {
    assert.deepEqual([older(age, first), older(age, first - 1)], [false, true], age);
  }
  assert.equal(older("never", 0), false);
  assert.equal(older("nonsense", 0), false);
  const { shown, older: rest } = page.recent([{ id: 1, changed: 0 }, { id: 2, changed: now }, { id: 3, changed: 0 }], "week", now, (c) => c.id === 3);
  assert.equal(JSON.stringify([shown, rest].map((list) => list.map(({ id }) => id))), "[[2,3],[1]]");
});

test("how the list is arranged falls back to folders and no age", () => {
  const read = (kept) => {
    page.localStorage = { getItem: () => kept };
    return JSON.stringify(page.listing());
  };
  const fallback = '{"group":"folder","age":"never"}';
  for (const kept of [null, "{", "7", '{"group":"x","age":1}']) assert.equal(read(kept), fallback, `${kept}`);
  assert.equal(read('{"group":"date","age":"month"}'), '{"group":"date","age":"month"}');
});
