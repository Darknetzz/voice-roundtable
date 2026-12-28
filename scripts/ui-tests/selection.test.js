// What is done with several conversations of the list at once (tauri/ui/selection.js). Run with
//   node --test scripts/ui-tests/selection.test.js

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(path.join(__dirname, "../../tauri/ui/selection.js"), "utf8");

/// The page's script with just enough around it, the commands it sends and what it asks.
function start(current) {
  const sent = [];
  const asked = [];
  const left = [];
  const page = vm.createContext({
    view: { current },
    drafts: { forget() {} },
    invoke: async (command, args) => sent.push([command, { ...args }]),
    askDelete: (text, run) => asked.push([text, run]),
    leaving: (what, run) => (left.push(what), run()),
    interrupting: (what, run) => run(),
  });
  vm.runInContext(SOURCE, page);
  return { page, sent, asked, left };
}
const settled = () => new Promise((done) => setTimeout(done));

test("a group is archived whole, without a question", async () => {
  const { page, sent, asked } = start(9);
  const [[label, archive]] = page.groupEntries("Work", [{ id: 1 }, { id: 2, pinned: true }]);
  assert.equal(label, "Archive all (2)");
  await archive();
  assert.deepEqual(sent, [1, 2].map((id) => ["archive_conversation", { id, archived: true }]));
  assert.equal(asked.length, 0);
});

test("a group is deleted once the user said so, the one open last", async () => {
  const { page, sent, asked, left } = start(1);
  const [, [label, remove, danger]] = page.groupEntries("Work", [{ id: 1 }, { id: 2, pinned: true }, { id: 3 }]);
  assert.equal(label, "Delete all (3)");
  assert.equal(danger, true);
  remove();
  assert.equal(sent.length, 0);
  assert.match(asked[0][0], /^Delete all 3 conversations in “Work”, 1 of them pinned\? /);
  asked[0][1]();
  await settled();
  assert.deepEqual(sent.map(([command, { id }]) => [command, id]), [2, 3, 1].map((id) => ["delete_conversation", id]));
  assert.equal(left.length, 1);
});

test("the question fits a group of one and one where all are pinned", () => {
  const { page, asked } = start(9);
  page.groupEntries("Today", [{ id: 1 }])[1][1]();
  page.groupEntries("Pinned", [{ id: 1, pinned: true }, { id: 2, pinned: true }])[1][1]();
  assert.match(asked[0][0], /^Delete the one conversation in “Today”\? /);
  assert.match(asked[1][0], /^Delete all 2 conversations in “Pinned”\? /);
});
