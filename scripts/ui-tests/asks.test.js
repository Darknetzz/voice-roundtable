// The lines of what a seat set going: what they say, and what their buttons send.
// Run with: node --test scripts/ui-tests/asks.test.js

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const file = path.join(__dirname, "../../tauri/ui/asks.js");

/// The page's script with just enough around it, and the commands it sends.
function start() {
  const said = [];
  const el = (tag, props = {}, ...children) => {
    const node = { tag, children, style: {}, classes: new Set(), ...props };
    node.append = (...more) => node.children.push(...more);
    node.classList = { toggle: (name, on) => (on ? node.classes.add(name) : node.classes.delete(name)) };
    return node;
  };
  const make = (tag, className, ...children) => el(tag, { className }, ...children);
  const context = vm.createContext({
    make,
    symbol: () => make("i", "icon"),
    invoke: (command, args) => (said.push([command, { ...args }]), Promise.resolve()),
    rgb: String,
    JOBS: { asked: "Waiting for you", running: "Running…", done: "Done" },
    shelfOf: (name) => (name === "app" ? { path: "/home/kim/app" } : undefined),
    pluginOn: () => context.on,
    on: true,
    opens() {},
    toast() {},
    view: { lines: [], edition: 3 },
  });
  context.window = context;
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  const line = (draw, shown) => {
    context.view.lines = [{}, shown];
    return context[draw](el("div"), shown);
  };
  return { line, said, context };
}

const words = (node) => (typeof node === "string" ? node : node.children.map(words).join(""));
const buttons = (node) => (typeof node === "string" ? [] : node.tag === "button" ? [node] : node.children.flatMap(buttons));
const DUE = Date.now() + 3 * 86_400_000;
const set = (fate, seat = "Ada", secret = false) => ({ kind: "remind", name: seat ?? "You", seat, text: "<b>tea</b>", reminder: [DUE, secret, fate] });

test("a reminder says who, when and what, as text, and can be cancelled while it waits", () => {
  const { line, said } = start();
  const drawn = line("reminderLine", set("waiting"));
  assert.match(words(drawn), /^Ada will remind you · .+: <b>tea<\/b> Cancel$/);
  buttons(drawn)[0].onclick();
  assert.deepEqual(said, [["drop_reminder", { index: 1, edition: 3 }]]);
  assert.match(words(line("reminderLine", set("waiting", null, true))), /^You set a reminder .+ · private/);
});

test("one that went off or was cancelled has no button", () => {
  const { line } = start();
  assert.equal(buttons(line("reminderLine", set("rung"))).length, 0);
  const dropped = line("reminderLine", set("dropped"));
  assert.ok(buttons(dropped).length === 0 && dropped.classes.has("dropped") && words(dropped).endsWith("cancelled"));
  assert.equal(words(line("reminderLine", { kind: "due", text: "tea", reminder: [DUE, false, null] })), "Reminder: tea");
});

const COMMAND = 'cargo test &&\n  echo "<b>ok</b>"';
const asks = (job, project = "app") => ({ kind: "command", name: "Ada", seat: "Ada", text: COMMAND, project, job });

test("a command is shown exactly as it runs, with its folder, and each button sends its own", () => {
  const { line, said } = start();
  const drawn = line("commandCard", asks("asked"));
  assert.ok(words(drawn).includes(COMMAND) && words(drawn).includes("/home/kim/app"));
  buttons(drawn).forEach((button) => button.onclick());
  assert.deepEqual(said.map(([command]) => command), ["run_command", "drop_task", "always_command"]);
  assert.ok(said.every(([, args]) => args.index === 1 && args.edition === 3));
});

test("a command can be run only where the project is there and the plugin is on", () => {
  const { line, context } = start();
  const labels = (shown) => buttons(line("commandCard", shown)).map(words);
  assert.deepEqual(labels(asks("asked", "gone")), ["Don't run"]);
  assert.deepEqual(labels(asks("running")), ["Stop"]);
  assert.deepEqual(labels(asks("done")), []);
  context.on = false;
  assert.deepEqual(labels(asks("asked")), ["Don't run"]);
});

test("what a command printed is folded under how it ended, as text", () => {
  const { line } = start();
  const shown = (text) => line("outputLine", { kind: "output", project: "app", text });
  const fold = shown("Exit code 1\n<b>no</b>\nbad").children[0];
  assert.equal(fold.tag, "details");
  assert.deepEqual(fold.children.map(words), ["The command in app: Exit code 1", "<b>no</b>\nbad"]);
  assert.equal(words(shown("Exit code 0")), "The command in app: Exit code 0");
});
