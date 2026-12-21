// Tags' colours and the headings of lists (tauri/ui/lists.js). Run with
//   node --test scripts/ui-tests/lists.test.js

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

test("a heading is a badge only when it is a tag", () => {
  const items = [{ tags: ["Debate", "group"] }];
  assert.equal(page.groupHeading(null, items).length, 0);
  assert.ok(page.groupHeading("debate", items)[0].children[0].classes.has("badge"));
  assert.equal(page.groupHeading("No tag", [{}])[0].children[0], "No tag");
  assert.equal(page.groupHeading("debate", items, false)[0].children[0], "debate");
});
