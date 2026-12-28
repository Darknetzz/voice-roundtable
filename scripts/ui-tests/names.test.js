// Names as links to their settings (tauri/ui/names.js). Run with
//   node --test scripts/ui-tests/names.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ui = path.join(__dirname, "../../tauri/ui");
const RED = [200, 0, 0];

function start(more = {}) {
  const opened = [];
  let drawn = 0;
  const node = (tag, className, ...children) => ({ tag, className, children, style: {}, classList: { add() {} } });
  const status = { children: [], replaceChildren: (...children) => ((status.children = children), drawn++) };
  const context = vm.createContext({
    make: node,
    rgb: (colour) => `rgb(${colour})`,
    $: () => status,
    tagOf: (name) => name.replace(/[^\p{L}\p{N}]/gu, ""),
    view: { me: ["Kriss", RED], cast: [["Old Margot", RED, null]], absent: [["Talia", RED, null]], about: null, ...more },
    window: { settingsOpen: (page) => opened.push(page) },
  });
  vm.runInContext(fs.readFileSync(path.join(ui, "names.js"), "utf8"), context, { filename: "names.js" });
  return { context, opened, status, drawn: () => drawn };
}
const click = (el) => el.onclick({ stopPropagation() {} });

test("the status has the name it begins with as a link, and is drawn again only when it changed", () => {
  const page = start({ about: ["Old Margot", RED] });
  page.context.drawStatus("Old Margot handed back to you");
  const [who, rest] = page.status.children;
  assert.deepEqual([who.children[0], who.style.color, rest], ["Old Margot", "rgb(200,0,0)", " handed back to you"]);
  click(who);
  assert.deepEqual(page.opened, ["seat:Old Margot"]);
  page.context.drawStatus("Old Margot handed back to you");
  assert.equal(page.drawn(), 1);
  page.context.view.about = null;
  page.context.drawStatus("Your turn · listening");
  assert.deepEqual([...page.status.children], ["Your turn · listening"]);
});

test("a tag opens who it names, here or gone, and yours your own page", () => {
  const { context, opened } = start();
  for (const name of ["oldmargot", "TALIA", "kriss"]) click(context.tag(name, RED));
  assert.deepEqual(opened, ["seat:Old Margot", "seat:Talia", "you"]);
});

test("a tag of a group or of everyone is no link", () => {
  const { context } = start();
  for (const name of ["everyone", "guards"]) assert.equal(context.tag(name).onclick, undefined);
});

test("a group a note is for is told from a seat, here or gone", () => {
  const { context } = start();
  const seats = ["Old Margot", "Talia", "Guards"].map((name) => vm.runInContext(`isSeat(${JSON.stringify(name)})`, context));
  assert.deepEqual(seats, [true, true, false]);
});

test("a name opens with Enter and Space, and no other key", () => {
  const { context, opened } = start();
  const who = context.nameLink("Talia", RED);
  for (const key of ["Enter", " ", "a"]) who.onkeydown({ key, preventDefault() {}, stopPropagation() {} });
  assert.deepEqual(opened, ["seat:Talia", "seat:Talia"]);
});
