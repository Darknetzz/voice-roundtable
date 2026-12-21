// Messages taken back, edited and deleted (tauri/ui/messages.js). Run with
//   node --test scripts/ui-tests/messages.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ui = path.join(__dirname, "../../tauri/ui");
const plain = (value) => JSON.parse(JSON.stringify(value));

/// The page's script with just enough around it, the commands it sends and what it asks.
function start(lines, answer = () => null) {
  const sent = [];
  const asked = [];
  const toasts = [];
  const typed = { value: "", focus() {} };
  const el = (tag, props = {}, ...children) => ({ tag, children, isConnected: true, focus() {}, ...props });
  const window = {};
  const context = vm.createContext({
    window,
    el,
    make: (tag, className, ...children) => el(tag, { className }, ...children),
    $: () => typed,
    rowButton: (icon, title, act) => ({ icon, act }),
    invoke: async (command, args) => (sent.push([command, args]), answer(command)),
    ask: (text, buttons) => asked.push([text, buttons]),
    askDelete: (text, run) => asked.push([text, [["Delete", run, true], ["Keep it"]]]),
    overlay: (box) => asked.push(box),
    unask() {},
    toast: (e) => toasts.push(`${e}`),
    sentence: (names) => names.join(" and "),
    fill: (draft) => ((typed.value = draft.text), (context.dm = draft.to)),
    addressing() {},
    sendable() {},
    view: { lines, attached: [], current: 10, key: 1, edition: 5 },
  });
  for (const name of ["drafts.js", "messages.js"]) vm.runInContext(fs.readFileSync(path.join(ui, name), "utf8"), context, { filename: name });
  context.drafts = window.drafts;
  window.drafts.show(context.view, { text: "", to: [] });
  const press = (line, icon) => (icon === "trash" ? context.deleteEntry(line)[1]() : context.editButton(line)[0].act());
  return { context, sent, asked, toasts, typed, press };
}

const me = (more = {}) => ({ kind: "me", text: "helo", files: [], fresh: false, ...more });
const model = (more = {}) => ({ kind: "model", text: "Hi.", files: [], ...more });

test("a message just sent goes back in the box, for those it was for", async () => {
  const lines = [me({ fresh: true })];
  const page = start(lines, () => ["helo", ["Ada"]]);
  await page.press(lines[0], "pencil");
  assert.deepEqual(plain(page.sent), [["take_back", { index: 0, edition: 5 }]]);
  assert.equal(page.typed.value, "helo");
  assert.deepEqual(plain(page.context.dm), ["Ada"]);
});

test("what is being written is not overwritten, nor sent to others", async () => {
  const lines = [me({ fresh: true })];
  const page = start(lines);
  page.typed.value = "a secret";
  await page.press(lines[0], "pencil");
  page.typed.value = "";
  page.context.view.attached = [["a.txt"]];
  await page.press(lines[0], "pencil");
  assert.equal(page.sent.length, 0);
  assert.equal(page.toasts.length, 2);
});

test("taken back after another conversation came on screen, it waits in its own", async () => {
  const lines = [me({ fresh: true })];
  const page = start(lines, () => {
    page.context.drafts.show({ current: 20, key: 2 }, { text: "", to: [] });
    return ["helo", []];
  });
  await page.press(lines[0], "pencil");
  assert.equal(page.typed.value, "");
  assert.equal(page.context.drafts.filed({ current: 10, key: 1 }).text, "helo");
});

test("deleting says how many go and what is not undone, and holds to the state it was asked in", async () => {
  const lines = [me(), { kind: "tool" }, model(), me(), { kind: "remember", proposed: [true, "dismissed"] }, model()];
  const page = start(lines);
  page.press(lines[0], "trash");
  const [text, buttons] = page.asked[0];
  assert.match(text, /what tools did\./);
  assert.doesNotMatch(text, /memories/);
  assert.deepEqual(plain(buttons.map(([label]) => label)), ["Only this", "This and the 3 messages after it", "Keep it"]);
  page.context.view.edition = 6;
  await buttons[1][1]();
  assert.deepEqual(plain(page.sent), [["delete_message", { index: 0, edition: 5, rest: true }]]);
});

test("an older message is changed in a box, and a reply can only be deleted", async () => {
  const lines = [me(), model()];
  const page = start(lines);
  page.press(lines[0], "pencil");
  const all = (node) => [node, ...(node?.children ?? []).flatMap(all)];
  const parts = all(page.asked[0]);
  parts.find((part) => part.tag === "textarea").value = "hello";
  await parts.find((part) => part.children?.[0] === "Save and ask again").onclick();
  assert.deepEqual(plain(page.sent), [["edit_message", { index: 0, edition: 5, text: "hello", again: true }]]);
  assert.equal(page.context.editButton(lines[1]).length, 0);
  assert.equal(page.context.deleteEntry(lines[1])[2], true);
  assert.equal(page.context.editButton({ kind: "task" }).length, 0);
  assert.equal(page.context.deleteEntry({ kind: "task" }), null);
});

test("the copies of a message to several seats are not counted as messages after it", () => {
  const copy = me({ locked: true, at: 7 });
  const page = start([copy, { ...copy }, model()]);
  page.press(page.context.view.lines[0], "trash");
  assert.deepEqual(plain(page.asked[0][1].map(([label]) => label)), ["Only this", "This and the message after it", "Keep it"]);
});
