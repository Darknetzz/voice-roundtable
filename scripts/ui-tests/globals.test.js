// The page's scripts share one scope: of two functions with one name the last is used for both,
// and nothing says so. Run with
//   node --test scripts/ui-tests/globals.test.js

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");

const UI = path.join(__dirname, "../../tauri/ui");

test("no two of the page's own functions have one name", () => {
  const files = [...fs.readFileSync(path.join(UI, "index.html"), "utf8").matchAll(/<script src="([^"]+)"/g)].map(([, file]) => file).filter((file) => !file.startsWith("vendor/"));
  assert.ok(files.includes("app.js"));
  const seen = new Map();
  const twice = [];
  for (const file of files) {
    // At the start of a line: what is inside a function or a script's own scope is indented.
    fs.readFileSync(path.join(UI, file), "utf8").split(/\r?\n/).forEach((line, i) => {
      const name = line.match(/^(?:async )?function\*? ([\w$]+)/)?.[1];
      if (!name) return;
      if (seen.has(name)) twice.push(`${name}: ${seen.get(name)} and ${file}:${i + 1}`);
      seen.set(name, `${file}:${i + 1}`);
    });
  }
  assert.ok(seen.size > 100, `${seen.size} functions read`);
  assert.deepEqual(twice, []);
});
