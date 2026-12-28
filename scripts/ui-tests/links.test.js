// Links in messages (followLink in tauri/ui/dom.js). Run with
//   node --test scripts/ui-tests/links.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../../tauri/ui/dom.js"), "utf8");
const code = source.match(/^function followLink[\s\S]*?^}/m)[0];

async function click(href, fails) {
  const [opened, said] = [[], []];
  const invoke = async (command, { url }) => {
    opened.push([command, url]);
    if (fails) throw fails;
  };
  const context = vm.createContext({ invoke, toast: (text) => void said.push(text) });
  vm.runInContext(code, context);
  context.followLink({ href, getAttribute: () => href });
  await new Promise(setImmediate);
  return { opened, said };
}

test("a web address is opened", async () => {
  for (const url of ["https://a.example/?game=1", "http://a.example", "HTTPS://a.example"]) {
    assert.deepEqual(await click(url), { opened: [["open_link", url]], said: [] });
  }
});

test("a link without a web address opens nothing and says so", async () => {
  for (const href of [null, "", "about:blank", "a.example/page", "#top", "mailto:a@a.example"]) {
    const { opened, said } = await click(href);
    assert.deepEqual([opened.length, said.length], [0, 1], String(href));
  }
});

test("a browser that cannot be opened is said", async () => {
  assert.deepEqual((await click("https://a.example", "no browser")).said, ["no browser"]);
});
