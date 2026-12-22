// The Markdown preview (tauri/ui/plugins/markdown.js): where links lead, headings, front matter,
// and the text as it is read, before it is made safe. Run with
//   node --test scripts/ui-tests/markdown.test.js

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const UI = path.join(__dirname, "../../tauri/ui");
const read = (file) => fs.readFileSync(path.join(UI, file), "utf8");

const work = { previews: [], changes: [], resets: [], states: [] };
const page = {
  work,
  pluginOn: () => true,
  folderOf: (at) => (at.includes("/") ? at.slice(0, at.lastIndexOf("/")) : ""),
};
page.window = page;
vm.createContext(page);
// In a scope of its own the library makes itself the page's `marked`.
vm.runInContext(read("vendor/marked.umd.js"), page);
vm.runInContext(read("plugins/markdown.js"), page);
const target = (file, link) => ({ ...page.mdTarget(file, link) });

test("links lead to the web, a heading or a file of the project", () => {
  assert.deepEqual(target("README.md", "https://example.com/a?b#c"), { web: "https://example.com/a?b#c" });
  assert.deepEqual(target("README.md", "#two%20words"), { slug: "two words" });
  for (const [file, link, to] of [
    ["README.md", "docs/a.md", "docs/a.md"],
    ["docs/a.md", "b.md#part", "docs/b.md"],
    ["docs/a.md", "./img/x%20y.png?raw=true", "docs/img/x y.png"],
    ["docs/deep/a.md", "../../LICENSE", "LICENSE"],
    ["docs/a.md", "/src/main.rs", "src/main.rs"],
  ])
    assert.deepEqual(target(file, link), { path: to }, link);
});

test("what leads out of the project or elsewhere leads nowhere", () => {
  for (const link of ["../../x.md", "/../x.md", "%2e%2e/%2e%2e/x.md", "javascript:alert(1)", "mailto:a@b.c", "file:///C:/x", "C:\\x", "C:/x", "//host/x.png", "\\\\host\\x.png", "..\\..\\x", "data:image/png;base64,AA", "%zz", "?a", "", null])
    assert.equal(page.mdTarget("docs/a.md", link), null, String(link));
});

test("headings are named as GitHub names them", () => {
  const seen = new Map();
  const names = ["Set up & run", "Files", "Files", "Blåbær: `x_y`", "Files 1"].map((text) => {
    const slug = page.mdSlug(text, seen);
    seen.set(slug, true);
    return slug;
  });
  assert.deepEqual(names, ["set-up--run", "files", "files-1", "blåbær-x_y", "files-1-1"]);
});

test("front matter is told from a line across the page", () => {
  const parts = (text) => ({ ...page.mdParts(text) });
  assert.deepEqual(parts("---\ntitle: A\ntags: [b]\n---\n# A\n"), { front: "title: A\ntags: [b]", body: "# A\n" });
  for (const text of ["---\n\nText\n\n---\n", "---\nSome words\n---\n", "# A\n---\nb: c\n---\n", ""]) assert.deepEqual(parts(text), { front: "", body: text });
});

test("only Markdown is previewed, and only while the plugin is on", () => {
  const [preview] = work.previews;
  assert.ok(preview.on() && preview.takes("Markdown") && !preview.takes("HTML"));
  page.pluginOn = (id) => id !== "workspace";
  assert.ok(!preview.on());
  page.pluginOn = () => true;
});

test("a file's line ends are no breaks, and boxes to tick are signs", () => {
  let html = "";
  page.DOMPurify = { sanitize: (dirty) => ((html = dirty), "") };
  page.DOMParser = class {
    parseFromString = () => ({ querySelectorAll: () => [], body: { childNodes: [] } });
  };
  page.make = () => ({});
  const box = { querySelectorAll: () => [], replaceChildren() {} };
  work.previews[0].draw(box, { project: 0, path: "a.md", text: "one\ntwo\n\n- [x] done\n- [ ] not\n" });
  assert.match(html, /<p>one\ntwo<\/p>/);
  assert.match(html, /☑ .*done[\s\S]*☐ .*not/);
  assert.doesNotMatch(html, /<br|<input/);
});
