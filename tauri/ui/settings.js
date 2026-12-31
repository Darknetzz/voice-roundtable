// The settings window. It edits a copy of the settings; a change is applied and saved once
// it has settled, so a slider being dragged or a name being typed is not applied at every step.

(() => {
/// How long an edited setting is left alone before it is applied and saved.
const SETTLE = 500;
/// How long the window says "Saved".
const SAVED_SHOWN = 2500;
/// How many pages left are kept for the Back button.
const TRAIL = 50;

let meta = null; // voices, a new seat of each agent, limits and the build line
let draft = null; // the settings being edited while the window is open; `draft.seat` is the list of seats
let cast = null; // the seats of the conversation on screen, edited in the same way
let castEdited = false; // they were edited and have not been applied yet
let draftEdited = false; // so were the settings
let asRead = {}; // both as the app has them, so what was edited here is known: see `reread`
let page = "general";
/// "app" for the settings of the app, "conversation" for those of the conversation on screen.
let scope = "app";
let openedFor = null; // the conversation whose settings are open
let seen = ""; // who was in it when its pages were drawn
let brief = ""; // its instructions, as typed
let briefEdited = false;
let sourced = null; // the strip that says which scenario the conversation came from, on show
let summing = null; // the summary on show: its controls, and what is typed over it
let wordings = {}; // the conversation's own wordings of what its seats are told: null for the app's
let wordingOpen = null; // the block whose wording the Prompt page opens on
let wordingTyped = null; // sends a conversation's wording that was typed and not yet saved
let trail = []; // the pages left, newest last, for the Back button: see `left`
let here = null; // the page on show, as the trail would hold it
let loads = 0; // how many times the settings were read to open them: only the newest counts
let applying = Promise.resolve(); // what closing was still putting into effect
let settling = null; // the timer of a change that has not been applied yet
let held = false; // a slider is held: a new size would move it under the pointer
let pressed = false; // a button of the mouse is down: a page drawn again now would lose the click
let stale = false; // the page is to be drawn again, once the box being typed in is left
let fading = null;
let noted = null; // the notes box of the seat's page on show: see `notesBox`

/// What a control reads and writes one value with: `check(...bind(draft, "keep_empty"), "Keep")`.
const bind = (obj, key) => [() => obj[key], (v) => (obj[key] = v)];
const hex = (c) => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
const unhex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
/// A seat's page is called by its place at the table: "seat-0". One of the conversation's own
/// seats is "cast-0".
const seatKey = (i) => `seat-${i}`;
const seatAt = (key) => (key.startsWith("seat-") ? Number(key.slice(5)) : -1);
const castKey = (i) => `cast-${i}`;
const castAt = (key) => (key.startsWith("cast-") ? Number(key.slice(5)) : -1);
/// Text kept under a name: presets go into an instructions box, snippets into the message box.
const KEPT = {
  preset: {
    list: "presets",
    title: "Presets",
    about: "Instructions kept under a name. Pick one under an instructions box to add its text there, from a menu sorted as this list is. Its type says which boxes offer it. Click one to edit it.",
    field: "Instructions",
    placeholder: "What the models are told",
    hint: "Added where the preset is picked.",
  },
  snippet: {
    list: "snippets",
    title: "Snippets",
    about: "Messages kept under a name, such as experiments to run. Pick one with the button beside the message box to put it there, from a menu sorted as this list is. Click one to edit it.",
    field: "Message",
    placeholder: "What you would type",
    hint: "Put in the message box, to change and send.",
  },
};
/// A preset's or snippet's page: "preset-0", "snippet-2".
const keptKey = (kind, i) => `${kind}-${i}`;
const keptAt = (kind, key) => (key.startsWith(`${kind}-`) ? Number(key.slice(kind.length + 1)) : -1);
/// The kind and place of the preset or snippet whose page `key` is, or null.
const keptOf = (key) => {
  for (const kind of Object.keys(KEPT)) if (keptAt(kind, key) >= 0) return [kind, keptAt(kind, key)];
  return null;
};
/// Whether nothing was put in a preset or snippet since it was added: such a one is never saved.
const blankKept = (kind, { name, text, tags }) => !text.trim() && !tags?.length && ["", `New ${kind}`].includes(name.trim());
/// The settings less the presets and snippets nothing was put in.
const filled = (config) => ({ ...config, ...Object.fromEntries(Object.keys(KEPT).map((kind) => [kind, config[kind].filter((item) => !blankKept(kind, item))])) });
/// A plugin's own page: "plugin-git", opened from Plugins.
const pluginKey = (id) => `plugin-${id}`;
/// The plugin whose page `key` is, or null.
const pluginOf = (key) => (key.startsWith("plugin-") ? meta.plugins.find((p) => pluginKey(p.id) === key) ?? null : null);
/// What is on a plugin's page below its switch, by plugin; one not here has no settings.
const PLUGIN_PAGES = {
  voice: () => pageLink("call", "Sound, listening and hotkeys…"),
  scenarios: () => pageLink("scenarios", "Scenarios…"),
  memories: () => pageLink("memories", "See and change them…"),
  workspace: () => pageLink("workspace", "Where the files sit…"),
  terminal: () => pageLink("workspace-terminal", "Where terminals sit, and the shell…"),
  phone: () => pageLink("phone", "Pair a phone, and the port…"),
  handoff: () => handoffSettings(),
  git: () => gitSettings(), diagnostics: () => diagnosticsSettings(),
  images: () => imagesSettings(), web: () => webSettings() };
/// The drawing on a plugin's page of what it adds to the window; one not here has none.
const PLUGIN_ART = { git: () => gitArt(), diagnostics: () => diagnosticsArt(), markdown: () => markdownArt() };
/// Whether a plugin is on in the settings being edited, and the one it is part of too.
const pluginSet = (id) => {
  const whole = meta.plugins.find((p) => p.id === id)?.requires;
  return !!draft.plugins[id] && (!whole || pluginSet(whole));
};
/// The app's pages that are a plugin's, there only while it is on: page, then plugin.
const PLUGIN_OWNS = { scenarios: "scenarios", workspace: "workspace", "workspace-editor": "workspace", "workspace-terminal": "terminal", phone: "phone", memories: "memories" };
const pageOff = (key) => {
  const owner = PLUGIN_OWNS[sceneOf(key) !== null ? "scenarios" : key];
  // Closed while something was still on its way, there are no settings to go by.
  return !!owner && !!draft && !pluginSet(owner);
};
/// The scenarios as last listed, for their tags: `scenes` is emptied on every page change.
let listedScenes = null;
/// Every tag in use in presets, snippets, agents and scenarios but `own` (the one being edited,
/// whose tags change as they are typed), each once (case ignored), sorted. Servers' tags are
/// not among them: those are worked out, never typed.
function knownTags(own) {
  const kept = [...draft.preset, ...draft.snippet, ...draft.seat].filter((item) => item !== own);
  const listed = (listedScenes ?? []).filter((scene) => scene.id !== own?.id);
  const all = [...kept, ...listed].flatMap((item) => item.tags ?? []);
  return tagged(all.map((tag) => ({ tags: [tag] }))).groups.map(([tag]) => tag);
}
/// A tags box (`tagInput`) for a preset, snippet, agent or scenario, offering the tags of the others.
function tagsBox(input, own, fixed) {
  const box = tagInput(input, () => knownTags(own), fixed);
  if (listedScenes === null)
    invoke("scenarios").then((list) => ((listedScenes = list), input.isConnected && box.refill()), () => {});
  return box;
}
/// The tags picked to narrow a list by, in lower case, per list ("agent", "preset", "snippet",
/// "scenario"), and the filter last drawn for each.
const narrowed = { agent: new Set(), preset: new Set(), snippet: new Set(), scenario: new Set() };
const filters = {};
/// The row over a list: the filter by tag and the menus that arrange it. `redraw` draws the list
/// again. Made before the list, since a tag no longer in use is let go.
function tagRow(kind, items, redraw, menus = arrangeMenus(kind, items, redraw)) {
  // With its menu open it is the same one again, or the menu would close at each tag picked.
  if (filters[kind]?.menu.ariaExpanded !== "true") filters[kind] = tagFilter(items, narrowed[kind], redraw);
  const filter = filters[kind];
  if (!filter) return menus && el("div", { className: "tags" }, menus);
  const none = narrowed[kind].size > 0 && !items.some((item) => hasTags(item, narrowed[kind]));
  return el("div", { className: "tags" }, filter, menus, ...(none ? [el("p", { className: "weak" }, "Nothing has all of these tags.")] : []));
}
/// The items shown of a list, as `arranged` gives them. Narrowed by tag, they are not grouped by it.
function laidOut(kind, items, nameOf) {
  const how = arrangement(kind);
  return arranged(items, narrowed[kind].size && how.group === "tag" ? { ...how, group: "none" } : how, nameOf);
}
/// Whether an item shows under the tags picked for its list.
const shownFor = (kind, item) => hasTags(item, narrowed[kind]);

/// A colour picked at random that reads well on the dark window: any hue, never dull or dim.
function randomColour() {
  const hue = Math.random() * 360;
  const saturation = 0.55 + Math.random() * 0.3;
  const lightness = 0.6 + Math.random() * 0.12;
  const chroma = (1 - Math.abs(2 * lightness - 1)) * saturation;
  const channel = (n) => {
    const k = (n + hue / 30) % 12;
    return Math.round(255 * (lightness - (chroma / 2) * Math.max(-1, Math.min(k - 3, 9 - k, 1))));
  };
  return [channel(0), channel(8), channel(4)];
}

/// A name picked at random for the voice's gender, one that none of `taken` has. The names are
/// the app's (`meta.names`): those for a female voice, then those for a male one.
function randomName(voice, taken) {
  const [f, m] = meta.names;
  const pool = { f, m }[voice.split("_")[0]?.[1]] ?? [...f, ...m];
  const used = new Set(taken.map((name) => name.toLowerCase()));
  const free = pool.filter((name) => !used.has(name.toLowerCase()));
  const from = free.length ? free : pool;
  return from[Math.floor(Math.random() * from.length)];
}

/// The Kokoro voices its makers grade best, best first; the select lists them above the rest.
const BEST_VOICES = [
  "af_heart", "af_bella", "af_nicole", "bf_emma", "af_aoede", "af_kore", "af_sarah",
  "am_fenrir", "am_michael", "am_puck",
];

/// "bf_emma" as "Emma · British female".
function voiceLabel(voice) {
  const [kind, name] = voice.split("_");
  const accent = { a: "American", b: "British" }[kind?.[0]];
  const gender = { f: "female", m: "male" }[kind?.[1]];
  if (!name || !accent || !gender) return voice;
  return `${name[0].toUpperCase()}${name.slice(1)} · ${accent} ${gender}`;
}

/// Pink for a female voice and blue for a male one; nothing for a name that says neither.
function voiceColour(voice) {
  return { f: "#f48fb1", m: "#64aaff" }[voice.split("_")[0]?.[1]] ?? "";
}

function edited() {
  if (castAt(page) >= 0) castEdited = true;
  else draftEdited = true;
  paintSource();
  // How the window looks is seen at once, before it is saved.
  if (draft) window.appearance(draft.appearance);
  nav();
  clearTimeout(settling);
  settling = setTimeout(settle, SETTLE);
}

async function settle() {
  if (held) {
    settling = setTimeout(settle, 100);
    return;
  }
  settling = null;
  await apply();
}

/// Let the seats in the conversation be dragged into another order, which is who answers first.
/// `items` are [row, name, handle]: the handle is grabbed, a row is dropped on. With `moved`,
/// a drop calls it with the places from and to instead.
function sortable(items, moved = null, hint = "Drag to change who answers first") {
  const names = items.map(([, name]) => name);
  const dropped = moved;
  let from = -1;
  const clear = () => items.forEach(([row]) => row.classList.remove("dragged", "before", "after"));
  items.forEach(([row, name, handle = row], at) => {
    handle.draggable = true;
    handle.title = hint;
    handle.ondragstart = (e) => {
      from = at;
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", name);
      row.classList.add("dragged");
    };
    handle.ondragend = () => ((from = -1), clear());
    row.ondragover = (e) => {
      if (from < 0) return;
      e.preventDefault();
      items.forEach(([other]) => other !== row && other.classList.remove("before", "after"));
      if (from !== at) row.classList.add(from > at ? "before" : "after");
    };
    row.ondrop = async (e) => {
      e.preventDefault();
      const moved = from;
      from = -1;
      clear();
      if (moved < 0 || moved === at) return;
      if (dropped) return dropped(moved, at);
      const order = [...names];
      order.splice(at, 0, ...order.splice(moved, 1));
      if (castEdited) await applyCast();
      invoke("order_seats", { names: order });
    };
  });
}

/// Put the edited seats of the conversation into effect. A name that could not be had comes
/// back as it was.
async function applyCast() {
  castEdited = false;
  const sent = cast;
  asRead.cast = structuredClone(cast);
  const names = await invoke("edit_seats", { seats: sent }).catch((e) => (showUnsaved(e), null));
  // Edited again meanwhile, the names are of what was typed before: the next answer has the right ones.
  if (!names || sent !== cast || castEdited || names.length !== cast.length) return;
  names.forEach((name, i) => (cast[i].name = asRead.cast[i].name = name));
  nav();
  const box = $("seat-name");
  const at = castAt(page);
  if (box && at >= 0 && document.activeElement !== box) {
    box.value = cast[at].name;
    box.oninput(false);
  }
  showSaved();
}

/// Put the draft into effect.
async function apply() {
  if (castEdited) await applyCast();
  if (!draftEdited) return;
  draftEdited = false;
  const sent = draft;
  const config = filled(draft);
  asRead.draft = structuredClone(config);
  const applied = await invoke("apply_settings", { config }).catch((e) => (showUnsaved(e), null));
  if (!applied) return;
  // A name that was taken comes back with a number. A name being typed is left alone.
  // Edited again meanwhile, the names are old: the next answer has the right ones.
  if (sent === draft && !draftEdited && applied.names.length === draft.seat.length) {
    applied.names.forEach((name, i) => (draft.seat[i].name = asRead.draft.seat[i].name = name));
    nav();
    const box = $("seat-name");
    const at = seatAt(page);
    if (box && at >= 0 && document.activeElement !== box) {
      box.value = draft.seat[at].name;
      box.oninput(false);
    }
  }
  if (applied.hotkeys && meta) {
    window.hotkeysChanged(applied.hotkeys);
  }
  if (applied.kept) {
    if (draft) {
      draft.plugins.workspace = true;
      show();
    }
    toast("Files & editor stays on: a file has changes that are not saved. Save or close it first.");
  }
  if (applied.saved) showSaved();
  else showUnsaved("in effect, but roundtable.toml could not be written");
}

/// What is wrong with the hotkeys, beside each. Under Wayland the desktop says so later, by an event of its own.
window.hotkeysChanged = (problems) => {
  if (!meta) return;
  meta.hotkeys = problems;
  for (const what of Object.keys(HOTKEYS)) $(`key-${what}`)?.replaceChildren(problems[what] ?? "");
};

/// Say that the settings were not saved, and why. It stays until the next save.
function showUnsaved(why) {
  const saved = $("saved");
  if (!saved) return;
  saved.replaceChildren(symbol("octagon-x"), `Not saved: ${why}`);
  saved.className = "bad";
  saved.style.opacity = 1;
  clearTimeout(fading);
}

function showSaved() {
  const saved = $("saved");
  saved.replaceChildren(symbol("check"), "Saved");
  saved.className = "good";
  saved.style.opacity = 1;
  clearTimeout(fading);
  fading = setTimeout(() => (saved.style.opacity = 0), SAVED_SHOWN);
}

// The controls. Each reads and writes one value of the draft.

function slider(get, set, { min, max, step = 1, show = (v) => v, log = false, onInput }) {
  // A logarithmic slider runs 0 to 1000 and maps onto the range.
  const to = (v) => (log ? (Math.log(v / min) / Math.log(max / min)) * 1000 : v);
  const from = (p) => {
    if (!log) return p;
    const v = min * Math.pow(max / min, p / 1000);
    return step >= 1 ? Math.round(v) : Number(v.toPrecision(2));
  };
  const out = el("output", {}, show(get()));
  const input = el("input", { type: "range", min: log ? 0 : min, max: log ? 1000 : max, step: log ? 1 : step });
  input.value = to(get());
  input.oninput = () => {
    const value = from(Number(input.value));
    set(value);
    out.textContent = show(value);
    onInput?.(value);
    edited();
  };
  return el("div", { className: "slider" }, input, out);
}

/// Have the volumes of these settings heard, without saving them.
const tryVolumes = ({ volume, sound_volume }) => invoke("set_volumes", { voices: volume, sounds: sound_volume });

/// A slider for one of the two, heard while it moves, before the change is saved.
const loudness = (key) => slider(...bind(draft, key), { min: 0, max: 100, show: (v) => `${v}%`, onInput: () => tryVolumes(draft) });

function text(get, set, placeholder = "") {
  const input = el("input", { type: "text", placeholder, spellcheck: false });
  input.value = get();
  input.oninput = () => (set(input.value), edited());
  return input;
}

function area(get, set, placeholder) {
  const input = el("textarea", { rows: 3, placeholder });
  input.value = get();
  input.oninput = () => (set(input.value), edited());
  return input;
}

/// The presets for `kind` of instructions ("group" or "personality") and those for any, as a menu:
/// picking one adds its text to what `get` gives, on a line of its own, and `done` is told.
/// Beside it, a link to the page where presets are made.
function presetPicker(kind, get, set, done) {
  const fits = draft.preset.filter((preset) => ["any", kind].includes(presetKind(preset)));
  // Those with no tag first, then each tag over its presets, sorted as the Presets page is.
  const option = (preset) => [draft.preset.indexOf(preset), keptName(preset), null, null, [preset.text, ...(preset.tags ?? [])].join("\n"), preset.text];
  const { loose, groups } = tagged(sorted("preset", fits, keptName));
  const options = [...loose.map(option), ...groups.flatMap(([tag, presets]) => [[null, tag], ...presets.map(option)])];
  const pick = adder(options, (i) => {
    const text = draft.preset[i].text.trim();
    const now = get().trimEnd();
    set(now ? `${now}\n${text}` : text);
    done();
  }, false, "Add a preset's text to these instructions", fits.length > 1);
  if (options.length) pick.querySelector("span").textContent = "Add a preset…";
  const manage = el("button", { className: "plain link" }, "Presets…");
  manage.onclick = () => (scope === "app" ? ((page = "presets"), show()) : window.settingsOpen("presets"));
  return el("div", { className: "pick presets" }, pick, manage);
}

/// The words filled in in every instructions box (`IN_INSTRUCTIONS` in `prompt.rs`).
const FILLED_HERE = "Filled in as it is sent: {me} the seat, {human} you, {back} your tag, {others} the other seats, {count} how many there are, {tags} and {names} the others' tags with and without @, {groups} the groups to tag, {language}.";

const FILLED_WORDS = new RegExp(`(${[...FILLED_HERE.matchAll(/\{\w+\}/g)].join("|")})`);

/// An instructions box with the words that are filled in coloured. Its own text is see-through: the
/// same is drawn behind it, as in the message box. `box.paint` is for a text put in by the page.
function worded(box) {
  const under = el("div", { className: "under", ariaHidden: "true" });
  box.paint = () => {
    // Every other piece is a word. A last empty line still takes its height.
    const pieces = (box.value ?? "").split(FILLED_WORDS).map((piece, i) => (i % 2 ? el("span", {}, piece) : piece));
    under.replaceChildren(...pieces, "\u200b");
    follow();
  };
  const follow = () => {
    // Not under the box's scrollbar, so the lines wrap alike: 2 is its borders.
    under.style.right = `${Math.max(box.offsetWidth - box.clientWidth - 2, 0) || 0}px`;
    under.scrollTop = box.scrollTop;
  };
  box.addEventListener("input", box.paint);
  box.addEventListener("scroll", follow);
  // Also told as it is first shown.
  if (window.ResizeObserver) new ResizeObserver(follow).observe(box);
  box.paint();
  return el("div", { className: "worded" }, under, box);
}

/// An instructions box with the presets for `kind` of it under it.
function instructions(kind, get, set, placeholder) {
  const box = area(get, set, placeholder);
  const picker = presetPicker(kind, get, set, () => (window.undo?.keep(box), (box.value = get()), box.paint(), edited()));
  return el("div", { className: "stack instructions" }, worded(box), picker);
}

/// Who you are, for every model: a taller box, as long as the models are given.
function aboutYou(changed) {
  const box = area(() => draft.about, (v) => ((draft.about = v), changed()), "Such as: what you do, what you know well, how you like answers");
  box.rows = 5;
  box.maxLength = 2000;
  return box;
}

/// You as the others see you: your picture, or your initials on your colour, and your name.
/// `redraw` brings it up to date as the fields below it are typed in.
function profile() {
  const face = el("i", { className: "face" });
  const name = el("strong");
  const about = el("small", { className: "weak" });
  const redraw = () => {
    const shown = draft.name.trim() || meta.account;
    name.textContent = shown;
    face.textContent = draft.picture || initials(shown);
    face.className = `face ${draft.picture ? "picture" : "initials"}`;
    face.style.background = draft.picture ? "" : rgb(draft.colour);
    about.textContent = draft.about.trim() ? "Told to every model" : "Nothing about you yet";
  };
  redraw();
  return { card: el("div", { className: "profile" }, face, el("div", { className: "stack" }, name, about)), redraw };
}

function colour(get, set) {
  const input = el("input", { type: "color" });
  input.value = hex(get());
  input.oninput = () => (set(unhex(input.value)), edited());
  return input;
}

/// A colour picker with a button beside it that picks one at random.
function colourPick(get, set) {
  const picked = colour(get, set);
  const random = el("button", { title: "Pick a colour at random" }, symbol("dices"));
  random.onclick = () => {
    picked.value = hex(randomColour());
    picked.dispatchEvent(new Event("input"));
  };
  return el("div", { className: "pick" }, picked, random);
}

/// A seat's icon: the one it picked, else its agent's logo, as `Seat::icon` decides.
const iconOf = (seat) => (/^(lucide|brands)\/[a-z0-9-]+$/.test(seat.icon ?? "") ? seat.icon : seat.agent);

/// Every icon a seat may pick, from `icons/index.js`, which is loaded when a picker first opens.
let iconIndex = null;
function iconList() {
  iconIndex ??= new Promise((done, fail) =>
    document.head.append(el("script", { src: "icons/index.js", onload: () => done(window.ICONS), onerror: fail })),
  );
  return iconIndex;
}

/// A seat's icon: a button that opens every icon to pick from, with a search box, and one that
/// goes back to its agent's logo.
function iconPick(seat) {
  const shown = symbol(iconOf(seat));
  const open = el("button", { title: "Pick an icon" }, shown, "Choose…");
  const reset = el("button", { title: "Its agent's logo" }, "Default");
  reset.disabled = !seat.icon;
  const panel = el("div", { className: "icon-grid", hidden: true });
  let cells = [];
  const mark = () => cells.forEach((cell) => cell.classList.toggle("on", cell.dataset.name === seat.icon));
  const set = (name) => {
    if (name) seat.icon = name;
    else delete seat.icon;
    icon(shown, iconOf(seat));
    reset.disabled = !seat.icon;
    panel.hidden = true;
    mark();
    edited();
  };
  reset.onclick = () => set("");
  open.onclick = async () => {
    panel.hidden = !panel.hidden;
    if (panel.hidden || panel.childElementCount) return;
    panel.append(el("span", { className: "weak" }, "Loading…"));
    const list = await iconList().catch(() => null);
    if (!list) return panel.replaceChildren(el("span", { className: "bad" }, "The icons could not be loaded."));
    const search = el("input", { type: "text", placeholder: "Search icons", spellcheck: false });
    const sections = [
      ["AI brands", "brands"],
      ["Lucide", "lucide"],
    ].map(([label, set_]) => {
      const own = list[set_].map(([file, words]) => {
        const name = `${set_}/${file}`;
        const cell = el("button", { className: "cell", title: words && words !== file ? `${file}: ${words}` : file });
        cell.append(symbol(name));
        cell.dataset.name = name;
        cell.dataset.find = ` ${file} ${words}`.toLowerCase().replace(/[-_.]/g, " ");
        cell.onclick = () => set(name);
        return cell;
      });
      cells.push(...own);
      return [el("small", {}, label), el("div", { className: "cells" }, ...own), own];
    });
    search.oninput = () => {
      const words = search.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
      for (const [head, grid, own] of sections) {
        let any = false;
        for (const cell of own) {
          cell.hidden = !words.every((word) => cell.dataset.find.includes(` ${word}`));
          any ||= !cell.hidden;
        }
        head.hidden = grid.hidden = !any;
      }
    };
    mark();
    panel.replaceChildren(search, ...sections.flatMap(([head, grid]) => [head, grid]));
    search.focus();
  };
  return el("div", { className: "stack icon-pick" }, el("div", { className: "pick" }, open, reset), panel);
}

/// A tick box. Ticking one can change what else is on the page, so the page is drawn again.
function check(get, set, label) {
  const input = el("input", { type: "checkbox", checked: get() });
  input.onchange = () => (set(input.checked), edited(), show());
  return el("label", { className: "check" }, input, label);
}

let fields = 0; // how many controls were given an id for their label
const gridRows = new WeakMap(); // what each row's label cell, as drawn, is about: for the search
/// A page's heading (`h2`) or a section's (`h3`), with what to know about it behind its ?.
const headed = (tag, text, ...about) => el(tag, {}, text, help(text, ...about));
/// The head of a page that is a list: its title, and at the right what adds to it, in reach however
/// long the list is.
const listHead = (title, about, ...buttons) =>
  el("div", { className: "list-head" }, headed("h2", title, about), el("div", { className: "buttons" }, ...buttons));

/// Rows of a label, its control and what to know about it, behind a ? after the label, or after
/// the control where there is none. The label is the control's own: a click on it goes there.
function grid(...rows) {
  const out = el("div", { className: "grid" });
  for (const [label, control, hint] of rows) {
    const top = control.tagName === "TEXTAREA" || ["instructions", "tall"].some((name) => control.classList.contains(name));
    const named = el("label", {}, label);
    const mark = hint ? help(label || control.textContent, hint) : "";
    const term = el("div", { className: top ? "term top" : "term" }, named, label ? mark : "");
    const own = "input, select, textarea";
    const field = control.matches?.(own) ? control : control.querySelector?.(own);
    if (field) {
      field.id ||= `field-${++fields}`;
      named.htmlFor = field.id;
      if (hint) field.ariaDescription = hint;
    }
    gridRows.set(term, { label, control, hint });
    out.append(term, mark && !label ? el("div", { className: "pick" }, control, mark) : control);
  }
  return out;
}

/// The dots are for the list of first words: the last-message list shows faces instead.
function dotsCheck() {
  const box = check(...bind(draft, "list_dots"), "Dots for who took part");
  box.querySelector("input").disabled = draft.list_last;
  box.classList.toggle("weak", draft.list_last);
  return box;
}

/// A tick box for `key` that matters only while the setting `needs` is on.
function checkUnder(needs, key, label) {
  const box = check(...bind(draft, key), label);
  box.querySelector("input").disabled = !draft[needs];
  box.classList.toggle("weak", !draft[needs]);
  return box;
}

/// Where what a seat reads in another conversation goes, and what stays out of it.
const PAST_WHO =
  "What a seat reads goes to its provider, such as Anthropic or OpenAI, also from a conversation you held with a local model alone. Scenarios are left out, and so is a conversation with Keep from other conversations in its menu.";

const state = (on, off = "Off") =>
  el("span", { className: `state ${on ? "good" : "bad"}` }, on ? "On" : off);

/// What was hidden in a list since its page was opened, as "kind name": it stays in its place until
/// the page is left (`show`), so that a slip can be put right.
const justHidden = new Set();

/// What a list ("agent", "server", "connector") shows of its items: those not hidden, or all with
/// Show hidden ticked. With them that tick, there only when something is hidden, and what is said
/// when nothing is left to show.
function unhidden(kind, items, hidden, nameOf) {
  const count = items.filter(hidden).length;
  const shown = items.filter((item) => !hidden(item) || showsHidden(kind) || justHidden.has(`${kind} ${nameOf(item)}`));
  if (!count) return { shown, above: [] };
  const tick = el("input", { type: "checkbox", checked: showsHidden(kind) });
  tick.onchange = () => (showHidden(kind, tick.checked), show());
  const above = [el("label", { className: "check weak" }, tick, `Show hidden (${count})`)];
  if (!shown.length) above.push(el("p", { className: "weak" }, count === 1 ? "The only one is hidden." : `All ${count} are hidden.`));
  return { shown, above };
}

/// A row's tick in a list that saves at once (Servers, Connectors), around the row's label.
function listSwitch(on, label, title, save) {
  const input = el("input", { type: "checkbox", checked: on, title });
  input.onchange = () => ((input.disabled = true), save(input.checked));
  return el("label", { className: "check", title }, input, label);
}

/// Whether a seat's server is turned off: its table is its provider, else its agent.
const serverOff = (seat) => {
  const table = plainOf(seat.provider || seat.agent);
  return meta.servers.some((server) => !server.enabled && plainOf(server.table) === table);
};

/// The parts of the app that can be exported and imported, with what the page calls them.
const PARTS = [
  ["conversations", "Conversations", "conversation"],
  ["presets", "Instruction presets", "preset"],
  ["snippets", "Message snippets", "snippet"],
  ["agents", "Agents", "agent"],
  ["servers", "Servers", "server"],
  ["connectors", "Connectors", "connector"],
  ["scenarios", "Scenarios", "scenario"],
  ["memories", "Memories", "memory"],
  ["settings", "Other settings", ""],
];

/// Those of the parts that are on.
const partsOn = () => PARTS.filter(([key]) => !pageOff(key));

/// What goes into an export. Not a setting: it lasts while the window is open.
const outgoing = { conversations: true, presets: false, snippets: false, agents: false, settings: false, servers: false, connectors: false, scenarios: false, memories: false, keys: false };

/// A tick box for the page's own state, not the settings: ticking it saves nothing.
function tick(get, set, label, disabled = false) {
  const input = el("input", { type: "checkbox", checked: get(), disabled });
  input.onchange = () => (set(input.checked), show());
  return el("label", { className: `check${disabled ? " weak" : ""}` }, input, label);
}

const backup = () => partsOn().some(([key]) => key !== "conversations" && outgoing[key]);

/// Export: a button per format while conversations are in it, one otherwise; off while
/// nothing is. The draft's choices go along, since they may not be saved yet.
function exportButtons() {
  const keyed = outgoing.servers || outgoing.connectors;
  const parts = { ...outgoing, scenarios: outgoing.scenarios && !pageOff("scenarios"), memories: outgoing.memories && !pageOff("memories"), keys: keyed && outgoing.keys };
  const send = (format) => invoke("export_all", { format, ask: draft.ask_where, zip: draft.export_zip, parts });
  const nothing = !partsOn().some(([key]) => outgoing[key]) || (!backup() && !view?.history?.length);
  const button = (label, format) => el("button", { disabled: nothing, onclick: () => send(format) }, symbol("download"), label);
  if (!outgoing.conversations) return el("div", { className: "buttons" }, button("Export", "json"));
  return el("div", { className: "buttons" }, button("Export as Markdown", "markdown"), button("As JSON", "json"));
}

/// What the last import did, shown under its button.
let imported = "";
/// What the picked files hold, while the parts to take are being ticked; and those ticks.
let incoming = null;
let taking = {};

/// The parts the picked files hold, each with how many, to tick.
function heldTicks() {
  const ticks = [];
  for (const [key, label, one] of partsOn()) {
    const n = incoming[key];
    if (!n) continue;
    const said = one ? `${label} (${n})` : label;
    ticks.push(tick(() => taking[key], (v) => (taking[key] = v), said));
  }
  return ticks;
}

function importBox() {
  const result = imported ? el("p", { className: "weak" }, imported) : "";
  if (!incoming) {
    const button = el("button", {}, symbol("upload"), "Choose files…");
    button.onclick = async () => {
      button.disabled = true;
      imported = "";
      try {
        incoming = await invoke("import_pick");
      } catch (e) {
        imported = `Not imported: ${e}`;
      }
      if (incoming && !partsOn().some(([key]) => incoming[key])) {
        imported = "Nothing in those files to import.";
        incoming = null;
      }
      taking = Object.fromEntries(partsOn().map(([key]) => [key, Boolean(incoming?.[key])]));
      if (draft) show();
    };
    return el("div", {}, el("div", { className: "buttons" }, button), result);
  }
  const go = el("button", { disabled: !partsOn().some(([key]) => taking[key]) }, symbol("upload"), "Import");
  const cancel = el("button", { onclick: () => ((incoming = null), show()) }, "Cancel");
  go.onclick = async () => {
    go.disabled = cancel.disabled = true;
    // A change still settling goes in first, so the import is not undone by it.
    if (settling !== null) {
      clearTimeout(settling);
      settling = null;
      await apply();
    }
    try {
      imported = await invoke("import_take", { parts: taking });
    } catch (e) {
      imported = `Not imported: ${e}`;
    }
    incoming = null;
    // Closed meanwhile, the window reads them when it is opened again.
    if (!draft) return;
    const fresh = await invoke("settings");
    if (!draft) return;
    meta = fresh;
    draft = meta.config;
    asRead.draft = structuredClone(draft);
    draftEdited = false;
    nav();
    show();
  };
  return el("div", {}, el("div", { className: "buttons checks" }, ...heldTicks()), el("div", { className: "buttons" }, go, cancel), result);
}

/// Restore defaults: the first click asks, a second one within a few seconds does it.
function defaultsButton() {
  const button = el("button", { className: "danger" }, "Restore defaults");
  let timer = 0;
  const reset = () => {
    clearTimeout(timer);
    timer = 0;
    button.textContent = "Restore defaults";
  };
  button.onclick = async () => {
    if (!timer) {
      button.textContent = "Restore all?";
      timer = setTimeout(reset, 4000);
      return;
    }
    reset();
    const defaults = await invoke("default_settings");
    if (!draft) return;
    draft = defaults;
    tryVolumes(draft);
    edited();
    show();
  };
  button.onblur = reset;
  return el("div", { className: "buttons" }, button);
}

// The pages.

/// A seat of the conversation by name, with its agent's icon, in its colour.
function seatLabel([name, colour, agent], here = true) {
  const label = el("span", { className: "named" }, ...(agent ? [symbol(agent)] : []), name);
  if (here) label.style.color = rgb(colour);
  else label.classList.add("weak");
  return label;
}

/// The list an item's page is about, the item's place in it, how such a page is called and what
/// the item goes by; null for any other page.
function itemsOf(key) {
  if (seatAt(key) >= 0) return [draft.seat, seatAt(key), seatKey, "name"];
  if (castAt(key) >= 0) return [cast, castAt(key), castKey, "name"];
  if (serverAt(key) >= 0) return [meta.servers, serverAt(key), serverKey, "table"];
  if (connectorAt(key) >= 0) return [meta.connectors, connectorAt(key), connectorKey, "name"];
  const kept = keptOf(key);
  return kept && [draft[kept[0]], kept[1], (i) => keptKey(kept[0], i), "name"];
}

/// The page on show as the trail keeps it, or null if there is no coming back to it: its item
/// was removed, or never saved. Items are kept with their name, since their places shift and the
/// lists are read anew when the settings switch between the app and the conversation.
function left() {
  if (!here) return null;
  const place = { ...here, scroll: $("page").scrollTop };
  const items = itemsOf(place.page);
  if (!items) return place;
  const [list, , , called] = items;
  return list.includes(place.item) ? { ...place, name: place.item[called] } : null;
}

/// What the page of a place left is called now, or null if it is gone.
function keyOf(place) {
  if (place.scope === "conversation" && place.of !== null && place.of !== (view?.current ?? null)) return null;
  const items = itemsOf(place.page);
  if (!items) return place.scope === "app" && pageOff(place.page) ? null : place.page;
  const [list, , key, called] = items;
  const same = list.indexOf(place.item);
  const at = same >= 0 ? same : list.findIndex((item) => item[called] === place.name);
  return at >= 0 ? key(at) : null;
}

/// What the Back button says it goes to.
function placeName(place) {
  const { page: key, name } = place;
  if (keptOf(key)) return name.trim() || "Unnamed";
  if (name) return name;
  if (pluginOf(key)) return pluginOf(key).name;
  if (sceneOf(key) !== null) return listedScenes?.find((each) => each.id === sceneOf(key))?.title || "the scenario";
  if (key === "call" && !pluginSet("voice")) return "Sound";
  if (inWorkspace(key)) return workspaceTitle(key);
  return { brief: "Instructions", transfer: "Import/Export" }[key] ?? key[0].toUpperCase() + key.slice(1);
}

/// Go back to the page left last, in the other settings if it was there.
async function goBack() {
  if (!draft || !trail.length) return;
  const place = trail.pop();
  dropBlank();
  here = null; // the page gone back from is not kept
  // Another server or connector may have been opened since: its edits are not this one's.
  if (editing?.was !== place.name) editing = null;
  if (linking?.was !== place.name) linking = null;
  if (place.page === "scenarios") scenes = null;
  if (await open(place.scope, () => keyOf(place))) $("page").scrollTop = place.scroll;
}

/// From an item's page up to its list. Having come from there, it is going back.
function up(list) {
  const last = trail.at(-1);
  if (last?.scope === scope && last.page === list) return goBack();
  page = list;
  show();
}

/// The button at the top of an item's page, up to the list called `label`.
function backTo(label, onclick) {
  const button = el("button", { className: "back", title: `Back to ${label}` }, symbol("lucide/chevron-left"), label);
  button.onclick = onclick;
  return button;
}

/// A page that is no more is not gone back to.
function forget(key) {
  trail = trail.filter((place) => place.page !== key);
  if (here?.page === key) here = null;
}

/// Save the conversation's instructions if they were changed. A change is a line in it, so this is
/// done when their box is left, not while they are typed.
async function saveBrief() {
  if (!briefEdited) return;
  briefEdited = false;
  const mine = loads;
  const problem = await invoke("set_brief", { text: brief }).then(() => null, String);
  if (!draft || loads !== mine) return;
  if (problem === null) return showSaved();
  briefEdited = true;
  showUnsaved(problem);
}

/// The conversation's texts that a scenario has too: what each is called, its place (none for what everyone is
/// told), how it is here and how it is in the files now. `only` is the place of the one page that is about one.
function sourceTexts(texts, only) {
  const all = [{ name: "Instructions for everyone", at: null, here: brief, there: texts.brief }];
  texts.seats.forEach((of, i) => of && cast[i] && all.push({ name: `${cast[i].name}${of[0] === cast[i].name ? "" : ` (${of[0]} in the scenario)`}`, at: i, seat: cast[i].name, here: cast[i].instructions, there: of[1] }));
  return only === undefined ? all : all.filter(({ at }) => at === only);
}
const differs = ({ here, there }) => here.trim() !== there.trim();

/// Which scenario this conversation came from, and whether its texts are still as the files have them, over the
/// pages that hold them. `only` is the place of the seat the page is about, null for the instructions. One from
/// before a conversation kept that can be tied to its scenario.
function sourceStrip(only) {
  if (!pluginOn("scenarios")) return [];
  const strip = el("div", { className: "source", role: "status", hidden: true });
  sourced = { strip, only, source: null, list: null };
  readSource(sourced);
  return [strip];
}

/// Ask the app how the files are now. They may be changed by another program at any time.
async function readSource(it) {
  const source = await invoke("scenario_source").catch(() => null);
  // Only a conversation in character mode is offered a scenario to be tied to.
  const list = !source && view?.character ? await invoke("scenarios").catch(() => null) : null;
  if (sourced !== it || !draft) return false;
  Object.assign(it, { source, list });
  paintSource();
  return true;
}
window.addEventListener?.("focus", () => sourced && draft && readSource(sourced));

/// Put the strip as things stand: also as the texts here are typed in.
function paintSource() {
  const it = sourced;
  if (!it || (!it.source && !it.list?.length)) return void (it && (it.strip.hidden = true));
  const { strip, only, source } = it;
  strip.hidden = false;
  if (!source) {
    const tie = adder(it.list.map(({ id, title }) => [id, title, "lucide/drama"]), async (id) => {
      const tied = await invoke("scenario_tie", { id }).catch((e) => (toast(e), null));
      if (tied === false) toast("None of the seats here is a character of that scenario.");
      if (sourced === it) readSource(it);
    }, false, "Say which scenario this conversation came from", it.list.length > 10);
    tie.querySelector("span").textContent = "Pick its scenario…";
    return strip.replaceChildren(
      symbol("lucide/drama"),
      el("span", {}, "Started from a scenario?"),
      help("Started from a scenario?", "Conversations from before the app kept this do not say which. Pick it, and their texts can be updated from its files. Who is which character is read off the names and the texts here. Nothing is changed until you say so."),
      el("div", { className: "buttons" }, tie),
    );
  }
  const { title, texts, problem } = source;
  const open = el("button", { className: "plain link", title: "Open this scenario in Settings" }, title);
  open.onclick = () => window.settingsOpen(sceneKey(source.id));
  const untie = el("button", { className: "plain link", title: "Forget that this conversation came from it. Its texts stay." }, "Unlink");
  untie.onclick = () =>
    askDelete(`Unlink this conversation from “${title}”? Its texts stay as they are.`, async () => {
      await invoke("scenario_tie", { id: null });
      if (sourced === it) readSource(it);
    }, "Unlink");
  const all = texts ? sourceTexts(texts, only) : [];
  const changed = all.filter(differs);
  const said = !texts
    ? `The scenario cannot be read: ${problem}`
    : !all.length
      ? "This seat is not one of its characters."
      : !changed.length
        ? only === undefined ? "Every text here is as in the scenario." : "The instructions here are as in the scenario."
        : only === undefined ? `Not as in the scenario: ${changed.map(({ name }) => name).join(", ")}.` : "The instructions here are not as in the scenario.";
  const more = [];
  if (texts?.lost.length) more.push(`No longer in the scenario: ${texts.lost.join(", ")}.`);
  if (texts?.new.length && only === undefined) more.push(`New in the scenario, not here: ${texts.new.join(", ")}.`);
  const update = el("button", { disabled: !changed.length }, symbol("lucide/refresh-cw"), only === undefined ? "Update from the scenario…" : "Update this from the scenario…");
  update.onclick = () => updateFrom(it);
  strip.replaceChildren(
    symbol("lucide/drama"),
    el("div", { className: "source-told" }, el("div", {}, "From the scenario ", open), el("div", { className: "weak" }, [said, ...more].join(" "))),
    help("From a scenario", "The texts here are copies, made as the conversation started: changing one does not change the scenario, and a change to the scenario's files comes here only when you update. Names, genders and the modifiers you picked are put in as they were then."),
    el("div", { className: "buttons" }, update, untie),
  );
}

/// Show each text that is not as in the scenario beside the scenario's, and put in those ticked.
async function updateFrom(it) {
  if (!(await readSource(it)) || !it.source?.texts) return;
  const changed = sourceTexts(it.source.texts, it.only).filter(differs);
  if (!changed.length) return;
  const of = draft;
  const ticks = changed.map(() => el("input", { type: "checkbox", checked: true }));
  const go = el("button", { className: "danger" }, "Replace");
  const keep = el("button", {}, "Keep what is here");
  ticks.forEach((tick) => (tick.onchange = () => (go.disabled = !ticks.some(({ checked }) => checked))));
  keep.onclick = () => unask();
  go.onclick = () => {
    unask();
    if (draft !== of) return;
    for (const [i, { at, seat, there }] of changed.entries()) {
      // Somebody may have been taken out meanwhile.
      if (!ticks[i].checked || cast[at]?.name !== seat) continue;
      if (at === null) [brief, briefEdited] = [there, true];
      else {
        cast[at].instructions = there;
        castEdited = true;
      }
    }
    if (briefEdited) saveBrief();
    if (castEdited) {
      clearTimeout(settling);
      settling = setTimeout(settle, SETTLE);
    }
    show();
  };
  const side = (name, text) => el("div", {}, el("small", {}, name), el("pre", { tabIndex: 0 }, text || "(empty)"));
  overlay(
    el(
      "section",
      { className: "source-update" },
      el("h3", {}, `Update from “${it.source.title}”`),
      el("p", { className: "weak" }, "The scenario's text replaces what is here, also what you changed here. It counts from the next reply."),
      ...changed.map(({ name, here, there }, i) =>
        el("div", { className: "change" }, el("label", { className: "check" }, ticks[i], name), el("div", { className: "sides" }, side("Here", here), side("In the scenario", there)))),
      el("div", { className: "buttons" }, go, keep),
    ),
  );
  keep.focus();
}

/// The conversation's summary: whether it is written, by whom, and its text. What changes while it is on
/// show is put in place by `fillSummary`, so that nothing else on the page is drawn again.
function summarySection() {
  const now = view?.summary ?? {};
  const on = el("input", { type: "checkbox", checked: !!now.on });
  const agents = (view?.templates ?? []).map(([name, colour, face]) => [name, name, face, colour]);
  if (now.by && !agents.some(([name]) => name === now.by)) agents.push([now.by, now.by]);
  const by = picker(agents, now.by ?? null, "Who writes the summary", (writer) => invoke("set_summary", { on: on.checked, writer }));
  on.onchange = () => invoke("set_summary", { on: on.checked, writer: by.value });
  const text = el("textarea", { rows: 8, maxLength: 6000, ariaLabel: "Summary" });
  const it = { on, by, text, was: null, key: view?.key, typed: false, state: el("p", { className: "weak", role: "status" }), again: el("button", {}) };
  text.oninput = () => (it.typed = true);
  text.onblur = () => void saveSummary(it);
  it.again.onclick = () => invoke("write_summary");
  summing = it;
  fillSummary(view);
  return [
    headed(
      "h3",
      "Summary",
      "Seats are shown the last 200 messages or so. With this on, an agent sums up what came before, and every seat is given that. It takes a request to that agent now and then, and its provider is sent what was said in the open, never private messages, notes or reasoning. Change the text as you like. When a message in it is edited or deleted, it is written again from the start, without your changes.",
    ),
    el("div", { className: "pick" }, el("label", { className: "check" }, on, "Sum up what seats are no longer shown"), by.button),
    text,
    el("div", { className: "buttons" }, it.again, it.state),
  ];
}

/// Bring the summary on show up to date. One being typed over is left as it is.
function fillSummary(view) {
  const it = summing;
  const now = view?.summary;
  if (!it || !now || view.key !== it.key) return;
  it.on.checked = now.on;
  if (it.by.value !== now.by) it.by.value = now.by;
  if (!it.typed && it.was !== now.text) it.text.value = it.was = now.text;
  it.text.hidden = !now.text && !it.typed;
  it.again.textContent = now.wrong ? "Try again" : now.text ? "Write it again" : "Write it now";
  it.again.hidden = !now.on || !now.needed;
  it.again.disabled = now.writing;
  it.state.className = now.wrong ? "bad" : "weak";
  it.state.textContent = now.wrong ? `Not written: ${now.wrong}` : now.writing ? "Writing…" : now.on && !now.needed ? "Nothing to sum up yet: the seats are shown all of it." : "";
}

/// Save the summary if it was typed over. If it was written on meanwhile, what was typed stays in the box and
/// is saved in its place the next time.
async function saveSummary(it = summing) {
  if (!it?.typed) return;
  it.typed = false;
  const typed = it.text.value;
  try {
    await invoke("edit_summary", { key: it.key, was: it.was, text: typed });
    it.was = typed;
    if (draft && it === summing) showSaved();
  } catch (e) {
    it.typed = true;
    it.was = view?.summary?.text ?? it.was;
    toast(`Your summary was not saved: ${e}`);
  }
  if (it === summing) fillSummary(view);
}

const pages = {
  servers: () => serversPage(),
  connectors: () => (scope === "app" ? connectorsPage() : plugsPage()),
  projects: () => projectsPage(),
  prompt: () => promptPage(),
  people: () => {
    const rows = el("div", { className: "grid people" });
    const here = new Set(view.cast.map(([name]) => name));
    const moving = [];
    for (const seat of [...view.cast, ...view.absent]) {
      const [name] = seat;
      const present = here.has(name);
      const row = el("div", { className: "row" });
      const grip = el("span", { className: "grip" }, present && view.cast.length > 1 ? symbol("grip-vertical") : "");
      if (present && view.cast.length > 1) moving.push([row, name, grip]);
      const at = cast.findIndex((own) => own.name === name);
      const more = el("button", { title: `Voice, model and instructions for ${name} here`, disabled: at < 0 }, symbol("settings"), "Settings");
      more.onclick = () => ((page = castKey(at)), show());
      const toggle = present
        ? el("button", { className: "out", title: `Take ${name} out of this conversation` }, symbol("x"), "Take out")
        : el("button", { title: `Bring ${name} back`, disabled: view.full }, symbol("plus"), "Bring back");
      toggle.onclick = () => {
        if (!present) invoke("join_conversation", { name });
        else if (view.holder !== name) invoke("leave_conversation", { name });
        else window.interrupting(`Taking ${name} out`, () => invoke("leave_conversation", { name }));
      };
      row.append(grip, seatLabel(seat, present), el("span", { className: present ? "state good" : "weak" }, present ? "In" : "Left"), more, toggle);
      rows.append(row);
    }
    sortable(moving);
    // A copy of a seat in the settings: from then on it is this conversation's own.
    const agentName = (agent) => meta.agents.find((fresh) => fresh.agent === agent)?.name;
    // Listed under each of their tags, the server's among them.
    const offered = view.templates.map(([name, colour, agent]) => {
      const seat = draft.seat.find((seat) => seat.name === name) ?? { name, agent };
      return { name, colour, agent, tags: agentTags(seat) };
    });
    const add = adder(
      tagged(offered).groups.flatMap(([tag, items]) => [
        [null, tag],
        ...items.map(({ name, colour, agent, tags }) => [
          name,
          agentName(agent) && agentName(agent) !== name ? `${name} · ${agentName(agent)}` : name,
          agent,
          colour,
          tags.join("\n"),
        ]),
      ]),
      (name) => invoke("add_seat", { name }),
      view.full || !view.templates.length,
      view.full ? "This conversation is full" : "Add a seat to this conversation",
      true,
    );
    const agents = el("button", { className: "plain link" }, symbol("users"), "Agents in the app settings…");
    agents.onclick = () => window.settingsOpen("agents");
    const nobody = !view.cast.length && !view.absent.length;
    return [
      ...sourceStrip(),
      headed("h2", "People", "A seat added here is a copy of one in the app settings: changing it changes this conversation only."),
      nobody ? el("p", { className: "weak" }, "Nobody is in this conversation yet. Add a seat below.") : rows,
      el(
        "div",
        { className: "pick add" },
        el("span", { className: "weak" }, view.full ? `The conversation is full (${draft.max_seats})` : view.templates.length ? "Add a seat" : "No agents to add"),
        add,
      ),
      agents,
    ];
  },

  brief: () => {
    const box = el("textarea", { rows: 6, maxLength: 8000 });
    box.placeholder = "Such as: this is a debate, Claude argues for and Grok against";
    box.value = brief;
    box.oninput = () => {
      brief = box.value;
      briefEdited = true;
      paintSource();
    };
    box.onblur = () => void saveBrief();
    // A handler that returns false cancels the key, so it returns nothing.
    box.onkeydown = (e) => {
      if (e.key === "Enter" && e.ctrlKey) saveBrief();
    };
    const picker = presetPicker("group", () => brief, (v) => (brief = v), () => {
      window.undo?.keep(box);
      box.value = brief;
      box.paint();
      briefEdited = true;
      saveBrief();
    });
    // The masks button's list: closing saves the instructions first, as it always does.
    const scenes = el("button", { className: "plain link", title: "Start a scenario: a new conversation with its characters" }, symbol("lucide/drama"), "Scenarios…");
    scenes.onclick = () => {
      settingsClose();
      $("scenario").click();
    };
    if (pluginOn("scenarios")) picker.append(scenes);
    // Not when drawn again in place, with another control in use.
    setTimeout(() => $("page").contains(document.activeElement) || box.focus());
    // Takes effect at once, from the next reply: it leaves no line.
    const character = el("input", { type: "checkbox", checked: !!view?.character });
    const actions = el("input", { type: "checkbox", checked: !!view?.actions, disabled: !view?.character });
    const past = el("input", { type: "checkbox", checked: !!view?.past, disabled: !!view?.character });
    past.onchange = () => invoke("set_past", { on: past.checked });
    const memories = el("input", { type: "checkbox", checked: view?.memories !== false, disabled: !!view?.character });
    memories.onchange = () => invoke("set_memories", { on: memories.checked });
    const web = el("input", { type: "checkbox", checked: view?.web !== false });
    web.onchange = () => invoke("set_web", { on: web.checked });
    const board = el("input", { type: "checkbox", checked: view?.board?.[0] !== false });
    board.onchange = () => invoke("set_board", { on: board.checked });
    character.onchange = () => {
      memories.disabled = character.checked;
      actions.disabled = !character.checked;
      past.disabled = character.checked;
      if (!character.checked) actions.checked = false;
      invoke("set_character", { on: character.checked });
    };
    actions.onchange = () => invoke("set_actions", { on: actions.checked });
    return [
      ...sourceStrip(null),
      headed("h2", "Instructions", "Given to everyone in this conversation, after those under Prompt in the app settings. Saved when you leave the box, or with Ctrl+Enter; a change adds a line to the conversation.", FILLED_HERE),
      worded(box),
      picker,
      el(
        "div",
        { className: "pick" },
        el("label", { className: "check" }, character, "Character mode"),
        help("Character mode", "Each seat plays a character in a scene, as its instructions describe, instead of an AI assistant in a call. On for imported scenarios."),
      ),
      el(
        "div",
        { className: "pick" },
        el("label", { className: "check" }, actions, "Actions"),
        help("Actions", "Characters may show what they do between asterisks, such as *takes a step back*. You see it in italics; the voice leaves it out. Needs character mode."),
      ),
      el(
        "div",
        { className: "pick" },
        el("label", { className: "check" }, past, "Seats can read previous conversations"),
        help("Seats can read previous conversations", `They can search your other conversations and read what was said there in the open: not private messages, notes or reasoning. ${PAST_WHO} Not in character mode. Counts from the next reply.`),
      ),
      ...(pluginOn("memories")
        ? [
            el(
              "div",
              { className: "pick" },
              el("label", { className: "check" }, memories, "Use memories"),
              help("Use memories", "Seats know the memories you kept and may propose new ones. Off, they are neither told nor asked. Not in character mode. Counts from the next reply."),
            ),
          ]
        : []),
      ...(pluginOn("web")
        ? [
            el(
              "div",
              { className: "pick" },
              el("label", { className: "check" }, web, "Use the web"),
              help("Use the web", "Seats may open web pages, and search if a search server is set on the Web plugin's page. Off, they are not offered it. Counts from the next reply."),
            ),
          ]
        : []),
      ...(pluginOn("board")
        ? [
            el(
              "div",
              { className: "pick" },
              el("label", { className: "check" }, board, "Use the board"),
              help("Use the board", "Seats are shown the board beside the messages and may change it. Off, they are neither, and what is on it stays for you. Counts from the next reply."),
            ),
          ]
        : []),
      ...summarySection(),
    ];
  },

  /// How turns go in this conversation. At once, from the next reply, as the switches under Instructions.
  flow: () => {
    // The conversation's own way of running turns, or the settings' (no flow); also at once.
    const own = view?.flow;
    const until = onOff(own?.until_tagged, draft?.until_tagged);
    const nextBy = el("select", {}, ...NEXT_BY.map(([value, label]) =>
      el("option", { value, selected: value === (own?.next_by ?? draft?.next_by ?? "order") }, label)));
    const sendFlow = () => {
      nextBy.disabled = until.value === "app";
      const flow = until.value === "app" ? null : { until_tagged: until.value === "on", next_by: nextBy.value };
      invoke("set_flow", { flow });
    };
    nextBy.disabled = !own;
    until.onchange = nextBy.onchange = sendFlow;
    const fair = ownSay(view?.fair, draft?.fair_rotation, "set_fair");
    const spaced = ownSay(view?.tag_space, draft?.tag_space, "set_tag_space");
    const whispers = ownSay(view?.whispers, draft?.whispers, "set_whispers");
    const openNotes = ownSay(view?.open_notes, draft?.open_notes, "set_open_notes");
    return [
      headed("h2", "Turns", "How turns go in this conversation. The app's own are under Turns & limits in its settings."),
      headed("h3", "Go on until tagged", "Seats talk on until one tags you: a reply that tags nobody passes the turn to the next one. The reply cap still ends it."),
      el("div", { className: "buttons" }, until, nextBy),
      headed("h3", "Fair rotation", "Two seats cannot tag each other back and forth while another waits for a turn. Your own tags always count. A seat can be left out of it on its page."),
      el("div", { className: "buttons" }, fair),
      headed("h3", "Whispers", "Seats are encouraged to write to one another alone, or to a group they share, beside what they say aloud. You see it as notes; the other seats do not."),
      el("div", { className: "buttons" }, whispers),
      headed("h3", "Open notes", "Seats are told that you can read their notes and whispers. You can either way: off, they do not know. Counts from the next reply."),
      el("div", { className: "buttons" }, openNotes),
      headed("h3", "Space after a tag", "A tag picked from the list that @ opens in the message box gets a space after it, to type on."),
      el("div", { className: "buttons" }, spaced),
    ];
  },

  general: () => [
    el("h2", {}, "General"),
    grid(
      [
        "Notifications",
        check(...bind(draft, "notifications"), `${LINUX ? "Your desktop" : "Windows"} tells you of replies while the app is in the background`),
        "Also of work that waits for you to run it, and of work that is done or failed. It says who and which conversation, not what was said. A click opens the conversation. Muted conversations and the one in a call are left out.",
      ],
      [
        "Updates",
        check(...bind(draft, "check_updates"), "Look for a new version at start and once a day"),
        "The app asks GitHub which versions there are. It downloads nothing until you press Update on the About page, where you can also look yourself.",
      ],
      [
        "Versions",
        choice(...bind(draft, "update_channel"), [["stable", "Stable"], ["dev", "Development builds"]]),
        "Which versions the app updates to. A development build comes with every change, and may be broken. Going back to Stable changes nothing at once: the next stable version is offered when it is out.",
      ],
    ),
  ],

  turns: () => [
    el("h2", {}, "Turns & limits"),
    el("h3", {}, "Turns"),
    grid(
      [
        "Go on until tagged",
        check(...bind(draft, "until_tagged"), "Seats talk on until one tags you"),
        "A reply that tags nobody passes the turn on; the reply cap still ends it. A conversation can choose its own.",
      ],
      [
        "Next to speak",
        choice(...bind(draft, "next_by"), NEXT_BY),
        "Who goes on when a reply tags nobody.",
      ],
      [
        "Fair rotation",
        check(...bind(draft, "fair_rotation"), "Stop two seats from tagging each other back and forth"),
        "While a seat waits, tags can call one other back once; then the one that waited longest speaks. Your own tags always count. A conversation can choose its own.",
      ],
      [
        "Whispers",
        check(...bind(draft, "whispers"), "Encourage seats to whisper to each other"),
        "In notes only you and those they are for see: one seat, or a group. A conversation can choose its own.",
      ],
      [
        "Open notes",
        check(...bind(draft, "open_notes"), "Tell seats that you can read their notes and whispers"),
        "You can either way: off, they do not know. A conversation can choose its own.",
      ],
    ),
    el("h3", {}, "Limits"),
    grid(
      [
        "Reply cap",
        slider(...bind(draft, "reply_cap"), { min: 1, max: meta.max_reply_cap, log: true }),
        "Most model replies after one thing you say.",
      ],
      [
        "Seats in a conversation",
        slider(...bind(draft, "max_seats"), { min: 1, max: meta.max_seats_limit }),
        "Most seats one conversation holds.",
      ],
      [
        "Give up on a reply after",
        slider(...bind(draft, "request_timeout_secs"), {
          min: 10,
          max: 180,
          show: (v) => `${v} s`,
        }),
      ],
    ),
    el("h3", {}, "Conversations"),
    grid(
      [
        "Previous conversations",
        check(...bind(draft, "past_conversations"), "Seats in new conversations can search and read them"),
        `What was said there in the open: not private messages, notes or reasoning. ${PAST_WHO} Conversations you have now stay as they are; each has its own switch under Instructions.`,
      ],
      [
        "Date and time",
        check(...bind(draft, "tell_time"), "Tell seats what time it is"),
        "With each reply they are asked for: the date and time on this computer, and where an hour or more passed between messages. Not in character mode, where the story has a time of its own.",
      ],
      [
        "Tags",
        check(...bind(draft, "tag_space"), "Add a space after a tag you pick"),
        "When you pick a seat or a group from the list that @ opens in the message box. A conversation can choose its own.",
      ],
      [
        "Empty conversations",
        check(...bind(draft, "keep_empty"), "Keep them in the list"),
        "Off removes one with nobody in it and nothing said when you leave it, and as the app starts.",
      ],
    ),
  ],

  presets: () => keptList("preset"),

  snippets: () => keptList("snippet"),

  scenarios: () => scenariosPage(),
  memories: () => memoriesPage(headed),

  you: () => {
    const { card, redraw } = profile();
    return [
      el("h2", {}, "You"),
      card,
      grid(
        ["Your name", text(() => draft.name, (v) => ((draft.name = v), redraw()), meta.account), "What the models call you. Empty uses your account's name on this computer."],
        ["Your picture", text(() => draft.picture, (v) => ((draft.picture = v), redraw()), "An emoji"), "Before your messages. Empty shows your initials."],
        ["Your colour", colourPick(() => draft.colour, (v) => ((draft.colour = v), redraw())), "Your name, and your @tag in a message."],
        ["About you", aboutYou(redraw), "Told to every model in every conversation."],
      ),
    ];
  },

  transfer: () => {
    const keyed = outgoing.servers || outgoing.connectors;
    const ticks = partsOn().map(([key, label]) => tick(() => outgoing[key], (v) => (outgoing[key] = v), label));
    // Not the keys: those go in a file only when asked for by themselves.
    const all = tick(
      () => partsOn().every(([key]) => outgoing[key]),
      (v) => partsOn().forEach(([key]) => (outgoing[key] = v)),
      "Select all",
    );
    return [
      el("h2", {}, "Import/Export"),
      el("h3", {}, "Export"),
      grid(
        [
          "Save to",
          check(...bind(draft, "ask_where"), "Ask where to save"),
          "Off, exports go in your Downloads folder.",
        ],
        ["What", el("div", {}, all, el("div", { className: "buttons checks" }, ...ticks)), "What goes in the export. Select all leaves Keys as it is."],
        [
          "Keys",
          el(
            "div",
            {},
            tick(...bind(outgoing, "keys"), "Include keys", !keyed),
            keyed && outgoing.keys ? el("p", { className: "weak" }, "The file will hold your keys. Keep it private.") : "",
          ),
          "Off, the keys and header values of servers and connectors are left out. Variables like ${NAME} stay.",
        ],
        [
          "Conversations",
          check(...bind(draft, "export_zip"), "Put them in one zip file"),
          "Off, conversations alone go into a folder, one file each. With anything else, it is all one zip file.",
        ],
        ["", exportButtons(), "Markdown is for reading: only JSON conversations can be imported again."],
      ),
      el("h3", {}, "Import"),
      grid([
        "From files",
        importBox(),
        "JSON or zip files exported here. Presets, snippets, agents, servers, connectors and scenarios are added when none here has the name, and memories when they are not here; other settings replace yours.",
      ]),
      el("h3", {}, "Reset"),
      grid(["Defaults", defaultsButton(), "Every setting and agent as it first was. Conversations and servers are kept."]),
    ];
  },

  plugins: () => {
    const row = (plugin) => {
      const count = settingCount(plugin);
      const open = count
        ? el("button", { title: `${plugin.name}: ${count} setting${count === 1 ? "" : "s"}, and what it does` }, symbol("sliders-horizontal"), "Settings", el("span", { className: "count" }, `${count}`))
        : el("button", { title: `About ${plugin.name}: it has no settings` }, symbol("info"), "About");
      open.onclick = () => ((page = pluginKey(plugin.id)), show());
      const name = el("div", { className: `plugin-name ${pluginSet(plugin.id) ? "" : "off"}` }, el("div", { className: "pick" }, pluginSwitch(plugin), help(plugin.name, plugin.about)), el("div", { className: "plugin-tags" }, ...pluginTags(plugin)));
      return [pluginTile(plugin), name, open];
    };
    const group = (heading, plugins) => (plugins.length ? [...groupHeading(heading, plugins, false), ...plugins.flatMap(row)] : []);
    return [
      headed("h2", "Plugins", "Parts of the app that can be turned off. They are built in: nothing is installed."),
      el(
        "div",
        { className: "grid plugins" },
        ...group("Enabled", meta.plugins.filter((plugin) => pluginSet(plugin.id))),
        ...group("Disabled", meta.plugins.filter((plugin) => !pluginSet(plugin.id))),
      ),
      allOff(),
    ];
  },
  workspace: () =>
    workspaceTab(
      [
        "Files",
        layoutCards("tree", [
          ["right", "Beside the conversation"],
          ["edge", "At the editor's far side"],
          ["left", "Under the conversation list"],
        ]),
        "Where the file tree sits.",
      ],
      ["", check(...bind(draft.files, "ignored"), "Show files ignored by git"), "They are dimmed. The seats never read them, shown or not."],
      ["", check(...bind(draft.files, "colours"), "Coloured icons"), "Icons are tinted by the kind of file."],
      ["", check(...bind(draft.files, "open_projects"), "Open the projects' folders at start"), "Off, each project starts folded when a conversation opens."],
      [
        "Row spacing",
        choice(...bind(draft.files, "rows"), [
          ["compact", "Compact"],
          ["normal", "Normal"],
          ["roomy", "Roomy"],
        ]),
      ],
    ),
  "workspace-editor": () =>
    workspaceTab(
      [
        "Editor",
        layoutCards("editor", [
          ["right", "Right of the conversation"],
          ["left", "Left of the conversation"],
        ]),
        "Which side of the conversation the editor sits on.",
      ],
      ["", check(...bind(draft.editor, "wrap"), "Wrap long lines"), "Diffs shown side by side are never wrapped: their rows would stop lining up."],
      ["", check(...bind(draft.editor, "line_numbers"), "Line numbers")],
      ["", check(...bind(draft.editor, "detect_indent"), "Take the indent from the file"), "A file that is already indented keeps its own way. The two settings below are for the others."],
      [
        "Indent with",
        choice(() => (draft.editor.tabs ? "tabs" : "spaces"), (v) => (draft.editor.tabs = v === "tabs"), [
          ["spaces", "Spaces"],
          ["tabs", "Tabs"],
        ]),
      ],
      ["Indent width", slider(...bind(draft.editor, "indent"), { min: 1, max: 8, onInput: () => $("workspace-preview")?.replaceWith(workspacePreview()) }), "Columns of an indent. A tab is drawn this wide in every file."],
      ["Font", pageLink("appearance", "Code font and size…"), "The editor and the terminals share the code font."],
    ),
  "workspace-terminal": () =>
    workspaceTab(
      [
        "Terminals",
        layoutCards("terminal", [
          ["right", "Under the editor"],
          ["bottom", "Under the conversation"],
          ["wide", "Under both"],
        ]),
        "Where terminals sit.",
      ],
      ...terminalRows(),
    ),

  appearance: () => {
    const look = draft.appearance;
    const [messageSize, codeSize, spacing, width] = meta.look;
    return [
      el("h2", {}, "Appearance"),
      themeCards(),
      grid(
        ["Accent", accentSwatches(), "Links, focus and the filled buttons. It stays as you change themes; the first one is the theme's own."],
        ...(look.theme === "custom"
          ? [
              ["Start from", choice(...bind(look, "base"), THEMES), "The theme that gives the colours you have not set, and those of code and the terminals."],
              ["Colours", ownColours(), "The colours of your Custom theme. Reset goes back to those of the theme it starts from."],
            ]
          : []),
      ),
      el("h3", {}, "Text"),
      grid(
        [
          "Size",
          slider(...bind(draft, "zoom"), {
            min: meta.zoom[0],
            max: meta.zoom[1],
            step: 5,
            show: (v) => `${v}%`,
          }),
          "Text and controls. Changes when you let go.",
        ],
        ["Window font", fontPick(...bind(look, "ui_font"), LINUX ? "The system's" : "Segoe UI"), "Any font installed on this computer."],
        ["Message font", fontPick(...bind(look, "message_font"), "As the window's")],
        [
          "Message size",
          slider(...bind(look, "message_size"), { min: messageSize[0], max: messageSize[1], show: (v) => `${v}px` }),
        ],
        ["Code font", fontPick(...bind(look, "code_font"), "Consolas"), "The editor, the terminals and code in messages."],
        [
          "Code size",
          slider(...bind(look, "code_size"), { min: codeSize[0], max: codeSize[1], show: (v) => `${v}px` }),
        ],
        [
          "Line spacing",
          slider(...bind(look, "line_spacing"), {
            min: spacing[0],
            max: spacing[1],
            step: 5,
            show: (v) => (v / 100).toFixed(2),
          }),
          "Messages and the editor.",
        ],
      ),
      el("h3", {}, "Layout"),
      grid(
        [
          "Density",
          choice(...bind(look, "density"), [
            ["comfortable", "Comfortable"],
            ["compact", "Compact"],
          ]),
          "Compact puts messages, rows and buttons closer together.",
        ],
        [
          "Message width",
          look.message_width
            ? slider(...bind(look, "message_width"), { min: width[0], max: width[1], step: 20, show: (v) => `${v}px` })
            : el("span", { className: "weak" }, "The whole window"),
        ],
        [
          "",
          check(() => !look.message_width, (v) => (look.message_width = v ? 0 : 860), "Use the whole width"),
        ],
        ["Motion", check(...bind(look, "reduce_motion"), "Reduce motion"), "No animations or fades."],
      ),
      el("h3", {}, "Messages"),
      grid(
      [
        "Messages",
        check(...bind(draft, "colour_messages"), "Colour the whole message"),
        "Off colours only the name.",
      ],
      [
        "Replies",
        check(...bind(draft, "reply_quote"), "Quote the message"),
        "Off only names who it is for.",
      ],
      [
        "Reasoning",
        check(...bind(draft, "show_thinking"), "Show what a seat thought"),
        "Opened with Thinking at the top of its reply. Never spoken or sent to other seats.",
      ],
      [
        "",
        checkUnder("show_thinking", "unfold_thinking", "Show thoughts unfolded"),
        "Thinking folds one away again.",
      ],
      [
        "Token usage",
        check(...bind(draft, "show_usage"), "Show the tokens used"),
        "On each reply, and for the whole conversation at its top.",
      ],
      [
        "Names",
        check(...bind(draft, "show_roles"), "Show role or model beside names"),
        "A character's role in a scenario, else the agent and model. Point at it for both.",
      ],
      [
        "",
        checkUnder("show_roles", "show_role_models", "Show the model with the role too"),
        "In a scenario, such as Guard · Claude · opus.",
      ],
      [
        "Notes",
        check(() => !draft.fold_notes, (v) => (draft.fold_notes = !v), "Show the seats' notes unfolded"),
        "Off, only who wrote one shows until it is opened.",
      ],
      ),
      el("h3", {}, "Conversation list"),
      grid(
      [
        "Conversations",
        dotsCheck(),
        "In the list on the left, when it shows the first words.",
      ],
      [
        "",
        check(...bind(draft, "list_last"), "Last message and who sent it"),
        "Off shows the first words instead.",
      ],
      [
        "Tags of conversations",
        choice(...bind(draft, "list_tags"), [["badges", "Shown in the list"], ["hover", "When pointed at"], ["hidden", "Hidden"]]),
        "Give a conversation tags with Tags… in its ⋮ menu. The list can be filtered by them either way.",
      ],
    ),
  ];
  },

  call: () => [
    el("h2", {}, pluginSet("voice") ? "Call" : "Sound & hotkeys"),
    ...(pluginSet("voice") ? [el("h3", {}, "Sound")] : []),
    grid(...(pluginSet("voice") ? [callVolume()] : []), [
      "App sounds",
      loudness("sound_volume"),
      pluginSet("voice") ? "The sound when a message comes, and when a call starts or ends." : "The sound when a message comes.",
    ], [
      "Messages",
      check(...bind(draft, "message_sound"), "Sound when a message comes"),
      pluginSet("voice") && "When it is not spoken: outside the call, or in another conversation.",
    ]),
    ...(pluginSet("voice") ? listening() : []),
    ...hotkeys(),
  ],

  phone: () => [
    headed("h2", "Phone", "The Android app shows your conversations on a phone and writes in them, through this computer: it has to be on, with this app open."),
    grid(
      [
        "Port",
        text(
          () => draft.phone.port,
          // One that is no port is left out until it is typed in full.
          (v) => Number(v) >= 1024 && Number(v) <= 65535 && Number.isInteger(Number(v)) && (draft.phone.port = Number(v)),
        ),
        `From 1024 to 65535. ${LINUX ? "A firewall here has to let it through, from your own network" : "Windows may ask to let the app through its firewall: allow private networks"}. A phone paired already has to be paired again after a change.`,
      ],
      ["Another address", text(...bind(draft.phone, "address"), "None"), "A name or address the phone tries besides this computer's own, such as one a VPN gives it. Counts for phones paired after."],
    ),
    el("div", { id: "phones" }, ...phonesBox()),
  ],

  about: () => {
    const link = (iconName, label, url) => {
      const button = el("button", { title: url }, symbol(iconName), label);
      button.onclick = () => invoke("open_link", { url }).catch(() => {});
      return button;
    };
    const news = el(
      "div",
      { className: "news", hidden: true },
      ...versions(meta.changelog).map(({ name, date, text }, i) =>
        el(
          "details",
          { open: i === 0 },
          el("summary", {}, name, el("span", { className: "weak" }, date)),
          el("div", { className: "text", innerHTML: markdown(text) }),
        ),
      ),
    );
    const uses = el(
      "div",
      { className: "news", hidden: true },
      ...dependencies(meta.dependencies).map(({ name, text }) =>
        el("details", {}, el("summary", {}, name), el("div", { className: "text", innerHTML: markdown(text) })),
      ),
    );
    // Each button shows its part under the page, and one is shown at a time.
    const parts = [];
    const opener = (iconName, label, title, part) => {
      const button = el("button", { title, ariaExpanded: "false" }, symbol(iconName), label);
      button.onclick = () => {
        const opens = part.hidden;
        for (const [other, its] of parts) {
          its.hidden = !(opens && its === part);
          other.ariaExpanded = String(!its.hidden);
          other.classList.toggle("on", !its.hidden);
        }
      };
      parts.push([button, part]);
      return button;
    };
    return [
      el(
        "div",
        { className: "about" },
        el("img", { src: "logo.svg", alt: "" }),
        el("h2", {}, "Voice Roundtable"),
        el("p", { className: "weak" }, "Version " + meta.build.replace(/^Voice Roundtable /, "")),
        el("p", { className: "weak" }, "Built " + new Date(Number(meta.built) * 1000).toLocaleString()),
        el("div", { id: "updates" }, ...updateBox()),
        el("p", {}, "One spoken call with Claude, GPT, Grok, Gemini and DeepSeek."),
        el(
          "div",
          { className: "links" },
          link("lucide/git-branch", "GitLab", "https://gitlab.roste.org/claude/voice-roundtable"),
          link("brands/github", "GitHub", "https://github.com/Darknetzz/voice-roundtable"),
          opener("scroll-text", "Changelog", "What each version brought", news),
          opener("lucide/package", "Dependencies", "What the app is built from and runs, with versions and licences", uses),
        ),
      ),
      news,
      uses,
    ];
  },

  agents: () => {
    const on = draft.seat.filter((seat) => seat.enabled).length;
    const rows = el("div", { className: "grid agents" });
    const { shown: seen, above } = unhidden("agent", draft.seat, (seat) => !seat.enabled, (seat) => seat.name);
    const tags = tagRow(
      "agent",
      seen.map((seat) => ({ tags: agentTags(seat) })),
      show,
      arrangeMenus("agent", seen, show, [["server", "Server"]]),
    );
    // Grouped by tag, only those typed count: the server's is what grouping by server is for.
    const shown = draft.seat
      .map((seat, i) => ({ seat, i, tags: seat.tags }))
      .filter(({ seat }) => seen.includes(seat) && shownFor("agent", { tags: agentTags(seat) }));
    let groups = laidOut("agent", shown, ({ seat }) => seat.name);
    if (arrangement("agent").group === "server") {
      const placed = groups[0][1].map((item) => [item, groupOf(item.seat)]).sort((a, b) => a[1].at - b[1].at);
      groups = [...Map.groupBy(placed, ([, where]) => where.label)].map(([label, items]) => [label, items.map(([item]) => item)]);
    }
    const row = ({ seat, i }) => {
      const label = el("span", { className: "named" }, symbol(iconOf(seat)), seat.name);
      if (seat.enabled) label.style.color = rgb(seat.colour);
      else label.classList.add("weak");
      if (seat.tags?.length) label.append(tagBadges(seat.tags));
      const more = el("button", { title: `Name, voice and model for ${seat.name}` }, symbol("settings"), "Settings");
      more.onclick = () => ((page = seatKey(i)), show());
      const drop = confirming(`Remove ${seat.name} from the table`, () => dropAgent(seat), () => {
        invoke("hush");
        draft.seat.splice(i, 1);
        edited();
        show();
      });
      const voice = el("span", {}, seat.enabled && pluginSet("voice") ? voiceLabel(seat.voice) : "");
      if (seat.enabled) voice.style.color = voiceColour(seat.voice);
      const offered = (on) => {
        seat.enabled = on;
        if (!on) justHidden.add(`agent ${seat.name}`);
      };
      rows.append(
        check(() => seat.enabled, offered, label),
        seat.enabled && serverOff(seat) ? el("span", { className: "state bad", title: "Its server is off under Servers" }, "Server off") : state(seat.enabled, "Hidden"),
        voice,
        more,
        drop,
      );
    };
    for (const [heading, items] of groups) {
      rows.append(...groupHeading(heading, items, arrangement("agent").group === "tag"));
      items.forEach(row);
    }
    // The same agent can sit more than once: each seat has its own name, voice and model.
    // Several entries may share an agent (each server in providers.toml), so they go by place.
    // A bare Custom is left out: it needs a server, and each one is listed by its own name.
    // They are listed under their server's tag.
    const fresh = meta.agents
      .map((fresh, at) => [fresh, at])
      .filter(([fresh]) => (fresh.agent !== "custom" || fresh.provider) && !serverOff(fresh));
    const add = adder(
      tagged(fresh.map(([fresh, at]) => ({ fresh, at, tags: [serverTag(fresh)] }))).groups.flatMap(([tag, items]) => [
        [null, tag],
        ...items.map(({ fresh, at }) => [String(at), fresh.provider ? `${fresh.name} · server` : fresh.name, iconOf(fresh), null, tag]),
      ]),
      (at) => {
        const fresh = meta.agents[Number(at)];
        draft.seat.push({ ...fresh, name: freeName(fresh.name), colour: randomColour() });
        page = seatKey(draft.seat.length - 1);
        edited();
        show();
      },
      false,
      "Add an agent",
      true,
    );
    const newSeats = el("button", { className: "plain link" }, symbol("lucide/user-plus"), "Names, voices and colours of new seats…");
    newSeats.onclick = () => ((page = "seats"), show());
    return [
      headed(
        "h2",
        "Agents",
        `${on} of ${draft.seat.length} can be added to a conversation, with the button in the bar above it: an unticked one is hidden there, and from this list. A new conversation starts with nobody.`,
      ),
      ...above,
      tags,
      rows,
      el(
        "div",
        { className: "pick add" },
        el("span", { className: "weak" }, "Add an agent"),
        add,
      ),
      el("div", { className: "buttons ender" }, newSeats),
    ];
  },
  seats: () => [
    headed("h2", "New seats", "What a seat gets when it is added to a conversation. It can be changed there afterwards."),
    ...autoSection(),
  ],
};

/// Who goes on when a reply tags nobody, as `turns::Next` names it.
const NEXT_BY = [["order", "Next in seating order"], ["quietest", "Whoever spoke least lately"]];

let phones = null; // what the app last said of the phones (`Remote::shown`)
let codeEnds = null; // the timer of the pairing code on show

/// The Phone page's pairing code and phones: drawn from `phones` alone, which `askPhones` gets.
function phonesBox() {
  if (!draft || !phones) return [];
  if (phones.problem) return [el("p", { className: "bad", role: "alert" }, `Phones cannot connect: ${phones.problem}`)];
  if (!phones.on) return [];
  const pair = (on) => invoke("phone_pair", { on }).then(askPhones, toast);
  const start = el("button", {}, symbol(phones.link ? "x" : "plus"), phones.link ? "Put the code away" : "Pair a phone");
  start.onclick = () => pair(!phones.link);
  const code = [];
  if (phones.link) {
    const picture = el("img", { className: "pair-code", alt: "The pairing code, as a QR code" });
    const url = URL.createObjectURL(new Blob([phones.picture ?? ""], { type: "image/svg+xml" }));
    picture.onload = picture.onerror = () => URL.revokeObjectURL(url);
    picture.src = url;
    const copy = el("button", {}, symbol("lucide/copy"), "Copy as a link");
    copy.onclick = () => navigator.clipboard.writeText(phones.link).then(() => copy.lastChild.replaceWith("Copied"), toast);
    code.push(el("p", {}, "Point the phone's camera at this, with the app installed. It works once, within two minutes."), picture, el("div", { className: "buttons" }, copy));
  }
  const rows = phones.phones.map((phone) => {
    const { id, name } = phone;
    const run = el("input", { type: "checkbox", checked: phone.tasks });
    run.onchange = () => invoke("phone_tasks", { id, on: run.checked }).then(askPhones, toast);
    const change = el("input", { type: "checkbox", checked: phone.settings });
    change.onchange = () => invoke("phone_settings", { id, on: change.checked }).then(askPhones, toast);
    const seen = phone.connected ? "Connected" : `Last here ${new Date(phone.seen).toLocaleString()}`;
    const out = squareButton("trash", `Remove ${name}`, () =>
      ask(`Remove ${name}? It is cut off now, and has to be paired again to connect.`, [["Remove", () => invoke("phone_forget", { id }).then(askPhones, toast), true], ["Keep it"]]),
    );
    return el("div", { className: "phone-row" }, symbol("lucide/smartphone"), el("span", {}, name, el("small", { className: "weak" }, seen)), el("div", { className: "may" }, el("label", { className: "check" }, run, "May run code tasks"), el("label", { className: "check" }, change, "May change settings")), out);
  });
  return [
    headed("h3", "Paired phones", "A phone that may run code tasks can press Run on work a seat hands to Claude Code or Codex. Where work runs without asking, a message from any of them can lead a seat to start some. One that may change settings can change you, turns and replies, agents, presets and snippets, but no servers, keys or plugins, and can copy your servers and agents to the phone. It gets the servers' keys only when you say yes to it here, each time. All of them can read your conversations, write in them and change a conversation's own settings."),
    ...(rows.length ? rows : [el("p", { className: "weak" }, "None yet.")]),
    el("div", { className: "buttons" }, start),
    ...code,
  ];
}

/// Ask what there is to show of the phones, and show it.
async function askPhones() {
  const told = await invoke("phones");
  const same = JSON.stringify({ ...told, seconds: 0 }) === JSON.stringify({ ...phones, seconds: 0 });
  phones = told;
  clearTimeout(codeEnds);
  if (told.link) codeEnds = setTimeout(askPhones, (told.seconds + 1) * 1000);
  if (!same && draft && page === "phone") $("phones")?.replaceChildren(...phonesBox());
}

let update = { is: "idle" }; // what the app last said of a newer version
/// The About page's part on updates: what is known, and the button for what can be done about it.
function updateBox() {
  const { is, version } = update;
  const line = (text, className = "") => el("p", { className }, text);
  const button = (iconName, label, act, disabled = false, className = "") => {
    const out = el("button", { disabled, className }, symbol(iconName), label);
    out.onclick = act;
    return out;
  };
  const look = (label, off) => button("refresh-cw", label, () => invoke("update_check").catch(toast), off);
  switch (is) {
    case "checking":
      return [look("Checking…", true)];
    case "newest":
      return [line("You have the newest version."), look("Check again")];
    case "failed":
      return [line(update.why, "bad"), look("Try again")];
    case "found":
      return [
        line(`Version ${version} is out.`),
        button("download", `Update to ${version}`, () => invoke("update_install").catch(toast), false, "accent"),
        el("details", { open: true }, el("summary", {}, "What is new"), el("div", { className: "text", innerHTML: markdown(update.notes) })),
      ];
    case "downloading":
      return [line(`Downloading ${version}: ${update.percent}%`), el("progress", { max: 100, value: update.percent, ariaLabel: "Download" })];
    case "ready":
      return [line(`Version ${version} is installed. It runs from the next start.`), button("refresh-cw", "Restart now", restart, false, "accent")];
    default:
      return [look("Check for updates")];
  }
}

/// Start again as the new version, asked first where something would be lost.
async function restart() {
  const typed = !!$("typed").value.trim() || drafts.any();
  const go = (sure) => invoke("update_restart", { typed, sure });
  const lost = await go(false).catch((e) => (toast(e), []));
  if (lost.length) ask(`Restart now? ${lost.join(" ")}`, [["Restart", () => go(true).catch(toast), true], ["Not now"]]);
}

let updateTold = false; // the app has told of updates since the page was loaded
/// What `update_status` answered as the page was loaded. Its answer may come after an event sent
/// later, and is then out of date: "checking" would stay on show.
function updateAnswered(now) {
  if (!updateTold) updateChanged(now);
}

/// A newer version was looked for, was found, or is on its way.
function updateChanged(now) {
  updateTold = true;
  update = now;
  document.body.classList.toggle("update", ["found", "ready"].includes(now.is));
  $("updates")?.replaceChildren(...updateBox());
  // Said once for each version. The mark on the settings stays.
  if (now.is !== "found" || !now.unasked || localStorage.getItem("told-of") === now.version) return;
  localStorage.setItem("told-of", now.version);
  toast(`Version ${now.version} is out. Click to see what is new and update.`, () => window.settingsOpen("about").catch(toast));
}

let knocking = null; // what the box open now asks about a phone, if it does
/// A phone came, went, waits to be let in or asks for the keys: that is asked in any window, settings open or not.
async function phonesChanged() {
  const [keys] = await Promise.all([invoke("phone_keys_asked"), askPhones()]);
  // One at a time: the other is asked once this one is answered, which is told here too.
  const now = phones.waiting ? `in ${phones.waiting}` : keys ? `keys ${keys[0]}` : null;
  if (now === knocking) return;
  // Answered in another window, or it gave up.
  if (knocking) unask();
  knocking = now;
  if (!now) return;
  const say = (command, args) => () => ((knocking = null), invoke(command, args).catch(toast));
  const both = (yes, command, args) => [[yes, say(command, { ...args, yes: true })], ["No", say(command, { ...args, yes: false })]];
  if (phones.waiting) {
    const [name, from] = phones.waiting;
    ask(`Let the phone “${name}” (${from}) read your conversations and write in them?`, both("Let it in", "phone_allow", {}));
  } else {
    const [number, name] = keys;
    ask(
      `Send the keys of your servers to the phone “${name}”? They are kept on it, encrypted, and a phone that is lost has them until you replace them. Only say yes if you just asked for this on the phone. It counts for this once.`,
      both("Send the keys", "phone_keys", { number }),
    );
  }
}

/// A select of [value, text] options. What is chosen can change the page, so it is drawn again.
function choice(get, set, options) {
  const select = el("select", {}, ...options.map(([value, label]) => el("option", { value, selected: value === get() }, label)));
  select.onchange = () => (set(select.value), edited(), show());
  return select;
}

/// The Call page's settings of how you are heard.
function listening() {
  return [
    el("h3", {}, "Listening"),
    grid(
      [
        "Languages you speak",
        text(
          () => draft.stt.languages.join(", "),
          (v) => (draft.stt.languages = v.split(",").map((l) => l.trim().toLowerCase())),
        ),
        "Codes such as en, no",
      ],
      [
        "Pause that ends your turn",
        slider(...bind(draft.stt, "silence_ms"), {
          min: 400,
          max: 2500,
          step: 50,
          show: (v) => `${v} ms`,
        }),
      ],
      [
        "Mic threshold",
        slider(...bind(draft.stt, "threshold"), {
          min: 0.003,
          max: 0.08,
          step: 0.001,
          log: true,
        }),
        "Raise if background noise keeps opening the mic.",
      ],
      [
        "Talk over the seats",
        check(...bind(draft.stt, "talk_over"), "With headphones"),
        "Keeps the mic open while a seat speaks, and speaking cuts it off, as Esc does. A cough can do it too. Without headphones the seats would hear themselves. A call on a phone goes by the phone's own setting.",
      ],
    ),
  ];
}

const callVolume = () => ["Call volume", loudness("volume"), "The seats' voices. The speaker button by your name has both volumes too."];

/// What on the Call page is there only with Voice on.
const voiceSettings = () => [grid(callVolume()), ...listening(), grid(...hotkeyRows(["mute", "talk"]))];

const HOTKEYS = {
  cut: ["Cut off", "Stops whoever speaks in the call, or in the main window, as Esc does."],
  mute: ["Mute the mic", "Mutes it, and unmutes it when pressed again."],
  talk: ["Hold to talk", "While a key is set, the mic is open only as long as you hold it down, and what you say is sent when you let go. It cuts off a seat that speaks. For calls on this computer."],
};

/// The rows of some of the keys that work in every program.
const hotkeyRows = (keys) => keys.map((what) => [HOTKEYS[what][0], keyBox(what), HOTKEYS[what][1]]);

/// The Call page's keys that work in every program.
function hotkeys() {
  return [
    headed("h3", "Hotkeys", "They work while another program has the focus, and are gone from that program. None is set until you pick one."),
    grid(...hotkeyRows(Object.keys(HOTKEYS).filter((what) => what === "cut" || pluginSet("voice")))),
  ];
}

/// A key as it is shown: `Ctrl+Shift+KeyM` is Ctrl+Shift+M.
const keyShown = (key) => key.replace(/\b(Key|Digit)(?=.$)/, "").replace("Super", SUPER);

/// The keys held in a `keydown`, as the settings write them: null while only Ctrl and such are, or for one other
/// programs cannot do without.
function pressedKey(e) {
  if (["Control", "Shift", "Alt", "Meta", "AltGraph"].includes(e.key) || !e.code) return null;
  const spare = /^(F\d+|Pause|ScrollLock)$/.test(e.code);
  if (!spare && !e.ctrlKey && !e.altKey && !e.metaKey) return null;
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super", e.code].filter(Boolean).join("+");
}

/// The box a hotkey is set in: click it and press the keys. Beside it what is wrong with them.
function keyBox(what) {
  const box = el("button", { type: "button" });
  const clear = el("button", { type: "button", title: "No key" }, symbol("x"));
  let waiting = false;
  const draw = () => {
    const key = draft.hotkeys[what];
    box.textContent = waiting ? `Press Ctrl, Alt or ${SUPER} and a key, or F1 to F24` : key ? keyShown(key) : "Pick a key";
    clear.hidden = !key;
  };
  const set = (key) => {
    waiting = false;
    if (key !== draft.hotkeys[what]) ((draft.hotkeys[what] = key), edited());
    draw();
  };
  box.onclick = () => ((waiting = true), draw());
  box.onblur = () => ((waiting = false), draw());
  box.onkeydown = (e) => {
    if (!waiting) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return (waiting = false), draw();
    const key = pressedKey(e);
    if (key) set(key);
  };
  clear.onclick = () => set("");
  draw();
  return el("div", { className: "keys" }, box, clear, el("span", { id: `key-${what}`, className: "bad" }, meta.hotkeys?.[what] ?? ""));
}

/// The tab of the Workspace page on show: the tabs, the preview all of them have, and its settings.
function workspaceTab(...rows) {
  return [
    headed("h2", "Workspace", "The files, editor and terminals of a conversation's projects: where they sit, and how they behave."),
    workspaceTabs(),
    workspacePreview(),
    grid(...rows),
  ];
}

/// The tabs themselves. The arrows go from one to the next, as a click does, and the focus stays on the one on show.
function workspaceTabs() {
  const tabs = WORKSPACE_TABS.filter(([key]) => !pageOff(key));
  const go = (key) => ((page = key), show(), $("workspace-tab")?.focus());
  const strip = el(
    "div",
    { className: "page-tabs", role: "tablist", ariaLabel: "Workspace" },
    ...tabs.map(([key, name, face]) => {
      const on = key === page;
      const tab = el("button", { className: on ? "on" : "", role: "tab", ariaSelected: String(on), tabIndex: on ? 0 : -1 }, symbol(face), name);
      if (on) tab.id = "workspace-tab";
      tab.onclick = () => go(key);
      return tab;
    }),
  );
  strip.onkeydown = (e) => {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!step || e.altKey || e.ctrlKey) return; // Alt+Left is Back
    e.preventDefault();
    const at = tabs.findIndex(([key]) => key === page);
    go(tabs[(at + step + tabs.length) % tabs.length][0]);
  };
  return strip;
}

/// The Workspace page's settings of the terminals, on their tab.
function terminalRows() {
  const args = area(() => draft.terminal.args.join("\n"), (v) => (draft.terminal.args = v.split("\n").filter((arg) => arg.trim())), "--login");
  // They belong to a shell of one's own.
  const own = () => (args.disabled = !draft.terminal.shell.trim());
  own();
  return [
    [
      "Shell",
      text(() => draft.terminal.shell, (v) => ((draft.terminal.shell = v), own()), LINUX ? "Your login shell" : "PowerShell"),
      `The program a terminal runs, such as ${LINUX ? "fish" : "cmd.exe"} or a full path. Empty is ${LINUX ? "your login shell" : "PowerShell"}.`,
    ],
    [
      "Shell arguments",
      args,
      "What a shell of your own is started with, one argument to a line. Not used while Shell is empty.",
    ],
    [
      "",
      check(...bind(draft.terminal, "close_on_switch"), "Close terminals with the conversation"),
      "Off, terminals stay open when another conversation opens.",
    ],
    ["", check(...bind(draft.terminal, "copy_on_select"), "Copy what is selected"), "Selecting text in a terminal copies it at once. Ctrl+C copies it either way."],
    ["", check(...bind(draft.terminal, "blink"), "Blinking cursor")],
    [
      "Cursor",
      choice(...bind(draft.terminal, "cursor"), [
        ["block", "Block"],
        ["bar", "Bar"],
        ["underline", "Underline"],
      ]),
    ],
    [
      "Scrollback",
      slider(...bind(draft.terminal, "scrollback"), { min: 500, max: 50000, step: 500, show: (v) => `${v} lines` }),
      "Lines a terminal keeps to scroll back to. More take more memory.",
    ],
  ];
}

/// A plugin's on/off, drawn as a switch. It moves to the other group of the list when used, so the
/// focus follows it by its id: by its place it would go to another plugin's switch.
function pluginSwitch(plugin, label = plugin.name) {
  const whole = meta.plugins.find((p) => p.id === plugin.requires);
  const held = !!whole && !pluginSet(whole.id);
  const id = `switch-${plugin.id}`;
  const input = el("input", { id, type: "checkbox", checked: pluginSet(plugin.id), disabled: held });
  input.onchange = () => ((draft.plugins[plugin.id] = input.checked), edited(), show(), $(id)?.focus());
  const why = held ? [el("small", { className: "weak" }, `Needs ${whole.name}`)] : [];
  return el("label", { className: "switch" }, input, label, ...why);
}

/// A button to one of the app's pages, on the page of the plugin it belongs to. Nothing while
/// the plugin is off, and the page with it.
function pageLink(key, label) {
  // The Call page stays without Voice, but what is Voice's on it does not.
  const button = el("button", { disabled: pageOff(key) || (key === "call" && !pluginSet("voice")) }, symbol("sliders-horizontal"), label);
  button.onclick = () => ((page = key), show());
  return el("div", { className: "buttons elsewhere" }, button);
}

/// How many settings a plugin has, on its own page and on the app's pages that are its: counted off
/// the pages, drawn unseen as for the search. A page that is a list of things, as Memories is, has none,
/// and a row that only leads to another page is none.
function settingCount({ id }) {
  const theirs = Object.keys(PLUGIN_OWNS).filter((key) => PLUGIN_OWNS[key] === id && !UNDRAWN.some(([undrawn, name]) => undrawn === key && !name));
  const own = id === "voice" ? voiceSettings() : id in PLUGIN_PAGES ? [PLUGIN_PAGES[id]()] : [];
  return rowsOf([...own, ...theirs.flatMap((key) => pages[key]())]).filter((row) => row.control && row.control.className !== "buttons elsewhere").length;
}

/// Turn every plugin off: the app with nothing but conversations.
function allOff() {
  const button = el("button", { disabled: !meta.plugins.some((p) => draft.plugins[p.id]) }, "Turn all off");
  button.onclick = () => {
    for (const plugin of meta.plugins) draft.plugins[plugin.id] = false;
    edited();
    show();
  };
  return el("div", { className: "buttons" }, button);
}

/// A plugin's icon on a tile, grey while it is off.
const pluginTile = (plugin) => el("span", { className: `plugin-tile ${pluginSet(plugin.id) ? "" : "off"}` }, symbol(plugin.icon));

/// A plugin's tags, which are its own and not typed.
const pluginTags = (plugin) => plugin.tags.map((tag) => el("span", { className: "tag fixed" }, tag));

/// A plugin's own page, opened from Plugins: what it is, its switch, its settings and the facts.
function pluginPage(plugin) {
  const back = backTo("Plugins", () => up("plugins"));
  const own = PLUGIN_PAGES[plugin.id];
  const art = PLUGIN_ART[plugin.id];
  const fact = (text) => el("span", {}, text);
  const tools = plugin.tools.map(([name, about]) => el("li", {}, el("code", {}, name), el("span", { className: "weak" }, about)));
  return [
    back,
    el(
      "div",
      { className: "plugin-head" },
      pluginTile(plugin),
      el("div", { className: "stack" }, el("h2", {}, plugin.name, ...pluginTags(plugin)), el("small", { className: "weak" }, `Built in · version ${plugin.version}`)),
      pluginSwitch(plugin, "On"),
    ),
    ...(art ? [art()] : []),
    el("p", {}, plugin.about),
    el("ul", { className: "plugin-does" }, ...plugin.features.map((line) => el("li", {}, line))),
    el("h3", {}, "Settings"),
    own ? own() : el("p", { className: "weak" }, "No settings of its own."),
    el("h3", {}, "Details"),
    grid(
      ["Version", fact(`${plugin.version}, the app's own`), "It is built into the app and updated with it."],
      ["Added in", fact(plugin.since)],
      ["By default", fact(plugin.by_default ? "On" : "Off")],
      ["Needs", fact(plugin.needs || "Nothing but the app"), plugin.needs && "Not part of the app: it uses the ones on this computer."],
      ["Tools for seats", tools.length ? el("ul", { className: "tall plugin-tools" }, ...tools) : fact("None"), `What seats can call while it is on${plugin.with_projects ? ", in a conversation with projects" : ""}. They only read.`],
    ),
  ];
}

// The drawings on the plugins' pages: a piece of the window made of plain elements, so it takes
// the theme's colours.

/// One element of a drawing.
const part = (className, ...children) => el("span", { className }, ...children);
/// A line of text in a drawing, as a bar `width` percent wide.
const bar = (width, className = "") => el("i", { className: `bar ${className}`, style: `width: ${width}%` });
/// The whole drawing. It says nothing the page's text does not.
function artwork(className, ...children) {
  const art = el("div", { className: `plugin-art ${className}` }, ...children);
  art.ariaHidden = "true";
  return art;
}

/// The tree with git's letters, beside a diff drawn as the Diffs setting says.
function gitArt() {
  const style = draft.git.diff;
  const row = (width, letter = "", kind = "") => part(`row ${kind}`, bar(width), part("letter", letter));
  const line = (width, sign = "", kind = "", word = null) => {
    const text = bar(width);
    if (word && (style === "words" || style === "split")) text.append(el("i", { className: "word", style: `left: ${word[0]}%; width: ${word[1]}%` }));
    return part(`row ${kind}`, ...(style === "split" ? [] : [part("sign", sign)]), text);
  };
  const del = line(72, "−", "del", [45, 25]);
  const adds = [line(84, "+", "add", [38, 36]), line(38, "+", "add")];
  const diff =
    style === "split"
      ? [part("pane", line(50), del, part("row filler"), line(62), line(30), line(44)), part("pane", line(50), ...adds, line(62), line(30), line(44))]
      : [part("pane", line(50), del, ...adds, line(62), line(30))];
  return artwork(
    `git diff-${style}`,
    part("pane", row(45), row(70, "M", "changed"), row(55, "A", "added"), row(80), row(60, "U", "added"), row(40)),
    ...diff,
  );
}

/// Code with problems underlined, over the list of them.
function diagnosticsArt() {
  const line = (width, kind = "") => part(`row ${kind}`, part("dot"), bar(width));
  const problem = (kind, width) => part(`row ${kind}`, symbol(kind === "error" ? "lucide/circle-x" : "lucide/circle-exclamation-point"), bar(width));
  return artwork(
    "diagnostics",
    part("pane", line(40), line(58, "error"), line(74), line(46, "warning"), line(30)),
    part("pane", problem("error", 64), problem("warning", 48)),
  );
}

/// A file's text with its marks, beside the same as it reads.
function markdownArt() {
  const line = (width, sign = "", kind = "") => part(`row ${kind}`, part("sign", sign), bar(width));
  const read = (kind, ...children) => part(`row ${kind}`, ...children);
  return artwork(
    "markdown",
    part("pane", line(45, "#", "title"), line(80), line(62), line(50, "-"), line(40, "-"), line(66, ">")),
    part("pane", read("title", bar(55)), read("", bar(92)), read("", bar(70)), read("", part("dot"), bar(56)), read("", part("dot"), bar(44)), read("quote", bar(74))),
  );
}

// The preview on the Workspace page and the samples in it: made-up files, code and a terminal, drawn as the settings
// being edited say. Plain elements, since the page is drawn again at each change and once more
// for the search: an editor or a terminal of its own would be left behind each time.

/// Two projects in the file tree: one opened by hand, the other as it is at the start.
function filesSample() {
  const { ignored, colours, open_projects, rows } = draft.files;
  const row = (depth, name, more = {}) => window.work.row({ name, ...more }, depth, !!more.open, colours);
  const folder = (depth, name, open, more) => row(depth, name, { dir: true, open, ...more });
  const sample = artwork(
    "tree-sample",
    folder(0, "my-app", true),
    folder(1, "src", true),
    row(2, "main.rs"),
    row(2, "page.ts"),
    ...(ignored ? [folder(1, "target", false, { ignored: true })] : []),
    row(1, "Cargo.toml"),
    row(1, "README.md"),
    folder(0, "notes", open_projects),
    ...(open_projects ? [row(1, "ideas.md"), row(1, "table.csv")] : []),
  );
  sample.dataset.rows = rows;
  return sample;
}

/// A new file in the editor, with its line of facts below. One line is too long to fit.
function editorSample() {
  const { wrap, line_numbers, tabs, indent } = draft.editor;
  const step = tabs ? "\t" : " ".repeat(indent);
  const lines = [
    [0, ["comment", "// Greets everybody at the table, one after the other, in the order in which they sat down."]],
    [0, ["keyword", "fn "], ["function", "greet"], ["punct", "("], ["", "names"], ["punct", ": &["], ["type", "String"], ["punct", "]) {"]],
    [1, ["keyword", "for "], ["", "name "], ["keyword", "in "], ["", "names "], ["punct", "{"]],
    [2, ["function", "println!"], ["punct", "("], ["string", '"Hello, {name}!"'], ["punct", ");"]],
    [1, ["punct", "}"]],
    [0, ["punct", "}"]],
  ].map(([depth, ...words], i) => [
    ...(line_numbers ? [part("number", String(i + 1))] : []),
    part("text-line", step.repeat(depth), ...words.map(([kind, text]) => part(kind && `syn-${kind}`, text))),
  ]);
  const code = part(`code${wrap ? " wrap" : ""}${line_numbers ? " numbered" : ""}`, ...lines.flat());
  code.style.tabSize = indent;
  return artwork("editor-sample", code, part("facts", tabs ? "Tabs" : `Spaces: ${indent}`));
}

/// A terminal after a command, its cursor waiting for the next one.
function terminalSample() {
  const { cursor, blink } = draft.terminal;
  const prompt = () => part("", "PS D:\\my-app> ");
  return artwork(
    "term-sample",
    part("text-line", prompt(), part("ansi-yellow", "cargo"), " test"),
    part("text-line", part("ansi-green", "   Compiling"), " my-app v0.1.0"),
    part("text-line", "test greets_all ... ", part("ansi-green", "ok")),
    part("text-line", "test greets_nobody ... ", part("ansi-red", "FAILED")),
    part("text-line", prompt(), part(`cursor cursor-${cursor}${blink ? " blink" : ""}`, " ")),
  );
}

/// The window with the three samples where the settings put them, beside a conversation.
function workspacePreview() {
  const said = (...widths) => part("said", ...widths.map((width) => bar(width)));
  const mine = (width) => part("said mine", bar(width));
  const preview = artwork(
    "workspace-preview",
    part("list", ...[70, 85, 55].map((width) => bar(width))),
    part("talk", mine(80), said(90, 60), said(75), mine(60), said(85, 90, 40)),
    part("entry", part("box")),
    filesSample(),
    editorSample(),
    ...(pluginSet("terminal") ? [terminalSample()] : []),
  );
  preview.id = "workspace-preview";
  Object.assign(preview.style, layoutAreas(draft.workspace, PREVIEW_SIZES));
  return preview;
}

/// Code hand-off's own settings, on its page.
function handoffSettings() {
  return grid(
    [
      "Run handed-off work",
      check(...bind(draft, "handoff_auto"), "Without asking"),
      `${RUNS_ALONE} A conversation and each of its projects can say otherwise.`,
    ],
    [
      "Stop handed-off work after",
      slider(...bind(draft, "handoff_timeout_mins"), { min: 5, max: 120, show: (v) => `${v} min` }),
      "Work a project's code agent was given.",
    ],
  );
}

/// The Git plugin's own settings, on its page.
function gitSettings() {
  const fetches = [0, 5, 15, 30, 60];
  if (!fetches.includes(draft.git.fetch_mins)) fetches.push(draft.git.fetch_mins);
  return grid(
    [
      "Diffs",
      choice(...bind(draft.git, "diff"), [
        ["lines", "Added and removed lines in colour"],
        ["words", "Lines, and the words that changed"],
        ["split", "Side by side"],
        ["plain", "Plain diff text"],
      ]),
      "How a file's diff is drawn in the editor.",
    ],
    [
      "Fetch",
      choice(() => String(draft.git.fetch_mins), (v) => (draft.git.fetch_mins = Number(v)), fetches.map((m) => [String(m), m ? `Every ${m} minutes` : "Never"])),
      "Fetch from the remotes of the projects on screen, so the Changes panel shows what is new there. Nothing asks for a password: a remote that needs one fails, and says so.",
    ],
  );
}

/// The Diagnostics plugin's own settings, on its page.
function diagnosticsSettings() {
  const d = draft.diagnostics;
  const flag = (key, label) => check(() => d[key], (v) => (d[key] = v), label);
  return grid(
    ["Check", flag("on_save", "When a file is saved"), "Check a project when one of its files is saved in the editor. The Problems panel has a button to check at any time."],
    ["Rust", flag("cargo", "cargo check"), "Where the project has a Cargo.toml."],
    ["", flag("clippy", "clippy in its place"), "Clippy's lints too. Slower."],
    ["TypeScript", flag("tsc", "tsc --noEmit"), "Where the project has a tsconfig.json and tsc in node_modules."],
    ["JavaScript", flag("eslint", "eslint"), "Where the project has an eslint config and eslint in node_modules."],
    ["Python", flag("ruff", "ruff check"), "Where the project has ruff.toml or [tool.ruff] in pyproject.toml, and ruff is on PATH."],
  );
}

/// The Web plugin's own settings, on its page.
function webSettings() {
  const it = draft.web;
  // Kept as typed while the box is written in; the app tidies them as it saves.
  const sites = (key, placeholder) => {
    const box = area(() => it[key].join("\n"), (v) => (it[key] = v.split("\n").filter((site) => site.trim())), placeholder);
    box.spellcheck = false;
    return box;
  };
  const what = el("input", { type: "text", placeholder: "What to search for", ariaLabel: "What to search for" });
  const go = el("button", {}, symbol("lucide/search"), "Search");
  const out = el("pre", { className: "searched", role: "status" });
  go.onclick = async () => {
    go.disabled = true;
    out.textContent = "Searching…";
    out.classList.remove("bad");
    try {
      out.textContent = await invoke("plugin", { id: "web", name: "try", args: { web: it, query: what.value } });
    } catch (error) {
      out.textContent = `${error}`;
      out.classList.add("bad");
    }
    go.disabled = false;
  };
  what.onkeydown = (e) => e.key === "Enter" && !go.disabled && go.click();
  return el(
    "div",
    {},
    grid(
      ["Search server", text(...bind(it, "search"), "such as https://searx.example.org"), "A SearXNG server of yours, with json among its search formats. Or the address of another that answers with a list of results in JSON, with {query} where the words go. Seats are offered no search without one. What they search for is sent to it, and you are not asked first. Put no key in the address."],
      ["Sites", check(...bind(it, "ask"), "Ask before a new site is opened"), "Off, seats open any public site unasked. A page can hold text meant to steer a seat, and an address it opens can carry something from the conversation, its projects or your memories to that site."],
      ["Always allowed", sites("sites", "example.com\n*.wikipedia.org"), "Opened without asking, one to a line. *.example.com is that site and all under it. Always allow on a card puts one here."],
      ["On your network", sites("local", "nas:8080"), "Sites on this computer or its network are refused, but for those named here, one to a line, with the port if the address has one. You are asked about these too, unless they are always allowed."],
    ),
    headed("h3", "Try the search", "Searches with the server above, as a seat would. The plugin has to be on."),
    el("div", { className: "pick" }, what, go),
    out,
  );
}

/// Try it on the Images page, kept while the page is drawn again: what is to be drawn, and what came of it.
const tried = { text: "", url: "", said: "", bad: false, busy: false };

/// Show what came of it, in `out` or where the page on screen has it.
function showTried(out = $("images-tried")) {
  if (!out) return;
  if (tried.url) out.replaceChildren(el("img", { className: "drawn", alt: tried.text, src: tried.url }));
  else out.replaceChildren(el("span", { className: tried.bad ? "bad" : "weak" }, tried.said));
  const go = $("images-try");
  if (go) go.disabled = tried.busy || !pluginSet("images");
}

/// The Images plugin's own settings, on its page. Nothing is asked of the image server before a button is pressed.
function imagesSettings() {
  const it = draft.images;
  const comfy = it.kind === "comfyui";
  const chosen = comfy ? "checkpoint" : "model";
  const ask = (name, more = {}) => invoke("plugin", { id: "images", name, args: { images: it, ...more } });

  const model = text(...bind(it, chosen), comfy ? "such as model.safetensors" : "the model's name");
  const list = el("button", { title: "Ask the image server for its models", disabled: !pluginSet("images") }, symbol("refresh-cw"));
  const hint = el("div", { className: "hint" });
  const models = el("div", { className: "stack" }, el("div", { className: "pick" }, model, list), hint);
  list.onclick = async () => {
    list.disabled = true;
    hint.replaceChildren(el("span", { className: "weak" }, "Asking for its models…"));
    try {
      const names = await ask("models");
      hint.replaceChildren();
      if (!names.length) return hint.append(el("span", { className: "weak" }, "It lists no models."));
      const pick = el("select", { ariaLabel: "Models it has" }, el("option", { value: "" }, "Pick one it has…"));
      for (const name of names) pick.append(el("option", { value: name, selected: name === it[chosen] }, name));
      pick.onchange = () => pick.value && ((model.value = it[chosen] = pick.value), edited());
      hint.append(pick);
    } catch (error) {
      hint.replaceChildren(el("span", { className: "bad" }, `No list of models: ${error}`));
    } finally {
      list.disabled = false;
    }
  };

  const number = (key, min, max, step) => {
    const input = el("input", { type: "number", min, max, step, value: it[key] });
    input.onchange = () => {
      const value = Number(input.value);
      if (input.value && value >= min && value <= max) ((it[key] = step === 1 ? Math.round(value) : value), edited());
      input.value = it[key];
    };
    return input;
  };

  const workflow = area(...bind(it, "workflow"), "Empty: the app's own steps, from a checkpoint to a picture");
  workflow.spellcheck = false;

  const servers = meta.servers.map((server) => [server.table, server.name || server.table]);
  if (it.server && !servers.some(([table]) => table === it.server)) servers.push([it.server, `${it.server} · not there`]);

  const what = el("input", { type: "text", value: tried.text, placeholder: "What to draw, such as: a cabin in the snow at night", ariaLabel: "What to draw" });
  what.oninput = () => (tried.text = what.value);
  const go = el("button", { id: "images-try", disabled: tried.busy || !pluginSet("images") }, symbol("lucide/image"), "Draw it");
  const out = el("div", { id: "images-tried", role: "status" });
  showTried(out);
  go.onclick = async () => {
    if (tried.url) URL.revokeObjectURL(tried.url);
    Object.assign(tried, { url: "", said: "Drawing… The first picture takes longest, while the model loads.", bad: false, busy: true });
    showTried();
    try {
      const bytes = Uint8Array.from(atob(await ask("try", { text: tried.text })), (c) => c.charCodeAt(0));
      tried.url = URL.createObjectURL(new Blob([bytes]));
    } catch (error) {
      Object.assign(tried, { said: `${error}`, bad: true });
    }
    tried.busy = false;
    // The settings may be closed by now.
    if (draft) showTried();
  };
  what.onkeydown = (e) => e.key === "Enter" && !go.disabled && go.click();

  return el(
    "div",
    {},
    grid(
      ["Drawn by", choice(...bind(it, "kind"), [["comfyui", "ComfyUI"], ["openai", "A server like OpenAI's"]]), "ComfyUI is a free program that runs image models on your own computer. The other is any server with OpenAI's images/generations."],
      comfy
        ? ["Address", text(...bind(it, "address"), "http://127.0.0.1:8188"), "Where ComfyUI is. It has to be running when a picture is asked for."]
        : ["Server", choice(...bind(it, "server"), [["", "Pick one…"], ...servers]), "One of those under Settings, Servers, which has its address and key."],
      ["Model", models, comfy ? "One of ComfyUI's checkpoints. In a workflow of your own it is {model}, if that has it." : "The image model, by the name the server has for it."],
      ["Size", text(...bind(it, "size"), comfy ? "1024x1024" : "the server's own"), `Width x height, such as 1024x1024. Pictures over 5 MB are not kept, so do not go far over that. ${comfy ? "Empty is 1024x1024." : "Empty it for a server that takes no size."}`],
      ...(comfy
        ? [
            ["Steps", number("steps", 1, 150, 1), "More takes longer. Models made to be fast want few. A workflow of your own has its own."],
            ["Guidance", number("cfg", 0, 30, 0.1), "How closely a picture keeps to its description (CFG). A workflow of your own has its own."],
          ]
        : []),
      ...(comfy
        ? [
            ["Leave out", text(...bind(it, "negative"), "such as: text, watermark"), "What is not to be on a picture: the negative prompt. In a workflow of your own it is {negative}."],
            ["Workflow", workflow, "A workflow of your own, for models the app's steps do not fit. In ComfyUI export it with Export (API), paste it here, and write {prompt} where the description goes. {negative}, {model}, {width}, {height} and {seed} are filled in too."],
          ]
        : []),
    ),
    headed("h3", "Try it", "Draws one picture with the settings above. It is shown here and kept nowhere in this app. The plugin has to be on."),
    el("div", { className: "pick" }, what, go),
    out,
  );
}

// The Appearance page's own controls.

const THEMES = [
  ["dark", "Dark"],
  ["black", "Black"],
  ["dim", "Dim"],
  ["light", "Light"],
  ["sepia", "Sepia"],
  ["contrast", "High contrast"],
  ["github-light", "GitHub Light"],
  ["github-dark", "GitHub Dark"],
  ["dracula", "Dracula"],
  ["nord", "Nord"],
  ["solarized-light", "Solarized Light"],
  ["solarized-dark", "Solarized Dark"],
  ["catppuccin-latte", "Catppuccin Latte"],
  ["catppuccin-mocha", "Catppuccin Mocha"],
  ["one-dark", "One Dark"],
  ["gruvbox-dark", "Gruvbox Dark"],
];

/// The themes as small windows drawn in their own colours: each card carries its `data-theme`.
/// The last is Custom: the theme it starts from with the colours set by hand.
function themeCards() {
  const look = draft.appearance;
  return el(
    "div",
    { className: "themes" },
    ...[...THEMES, ["custom", "Custom"]].map(([key, label]) => {
      const card = el(
        "button",
        { className: `theme${look.theme === key ? " on" : ""}`, title: label },
        el("span", { className: "sample" }, el("i", { className: "side" }), el("i", { className: "said" }), el("i", { className: "mine" })),
        el("span", {}, label),
      );
      card.dataset.theme = key === "custom" ? look.base || look.theme : key;
      if (key === "custom") {
        for (const [name] of COLOUR_NAMES) {
          if (look.colours[name]) card.style.setProperty(`--${name}`, hex(look.colours[name]));
        }
      }
      card.setAttribute("aria-pressed", look.theme === key);
      card.onclick = () => {
        // Custom starts from the theme on screen the first time, and as it was left after that.
        if (key === "custom") look.base ||= look.theme;
        look.theme = key;
        edited();
        show();
      };
      return card;
    }),
  );
}

/// How wide each column of a drawing of the window is, and how high its rows: the first two of what
/// is above the terminals, then the terminals, the message box, and terminals under both.
const CARD_SIZES = { list: "34px", talk: "1fr", files: "26px", code: "56px", rows: ["3fr", "1fr", "22px", "12px"], wide: "20px" };
const PREVIEW_SIZES = {
  list: "minmax(0, 170fr)",
  talk: "minmax(0, 200fr)",
  files: "minmax(0, 170fr)",
  code: "minmax(0, 360fr)",
  rows: ["44px", "minmax(0, 1fr)", "84px", "28px"],
  wide: "86px",
};

/// The grid of a drawing of the window with the workspace's parts at these places, as `place()` in
/// workspace.js puts them: columns of four rows, with a fifth for wide terminals. With the Terminal
/// plugin off, what is beside the terminals has their room.
function layoutAreas({ editor, tree, terminal: placed }, sizes = CARD_SIZES) {
  const terminal = pluginSet("terminal") ? placed : null;
  const files = tree === "left" ? [] : [[sizes.files, ["files", "files", "files", "files"]]];
  const under = terminal === "right" ? "terms" : "editor";
  const code = [sizes.code, ["editor", "editor", under, under]];
  const pane = tree === "edge" ? [code, ...files] : [...files, code];
  const talk = [sizes.talk, ["talk", "talk", terminal === "bottom" ? "terms" : "talk", "entry"]];
  const list = [sizes.list, tree === "left" ? ["list", "files", "files", "files"] : ["list", "list", "list", "list"]];
  const main = editor === "left" ? [...pane.reverse(), talk] : [talk, ...pane];
  const rows = [0, 1, 2, 3].map((row) => [list, ...main].map(([, parts]) => parts[row]).join(" "));
  const wide = terminal === "wide";
  if (wide) rows.push([list[1][3], ...main.map(() => "terms")].join(" "));
  return {
    gridTemplateColumns: [list, ...main].map(([width]) => width).join(" "),
    gridTemplateRows: [...sizes.rows, ...(wide ? [sizes.wide] : [])].join(" "),
    gridTemplateAreas: rows.map((row) => `"${row}"`).join(" "),
  };
}

/// Where a part of the workspace (`editor`, `tree` or `terminal`) sits, as small drawings of the
/// window, one for each [value, text]. The other parts are drawn where they are set to sit now.
function layoutCards(key, options) {
  return el(
    "div",
    { className: "layouts tall" },
    ...options.map(([value, label]) => {
      const on = draft.workspace[key] === value;
      const lit = { editor: "editor", tree: "files", terminal: "terms" }[key];
      const parts = ["list", "talk", "entry", "files", "editor", ...(pluginSet("terminal") ? ["terms"] : [])];
      const sample = el("span", { className: "sample" }, ...parts.map((part) => el("i", { className: part === lit ? `${part} lit` : part })));
      Object.assign(sample.style, layoutAreas({ ...draft.workspace, [key]: value }));
      const card = el("button", { className: `layout${on ? " on" : ""}`, title: label }, sample, el("span", {}, label));
      card.setAttribute("aria-pressed", on);
      card.onclick = () => ((draft.workspace[key] = value), edited(), show());
      return card;
    }),
  );
}

/// What the theme makes a colour now, as #rrggbb for a colour picker.
function themeColour(name) {
  const probe = el("i", { hidden: true });
  document.body.append(probe);
  probe.style.color = `var(--${name})`;
  const made = getComputedStyle(probe).color;
  probe.remove();
  // A mixed colour comes as `color(srgb 0.1 0.2 0.3)`, any other as `rgb(26, 51, 77)`.
  const whole = made.startsWith("color(") ? 255 : 1;
  return hex(made.match(/[\d.]+/g).slice(0, 3).map((part) => Math.round(Number(part) * whole)));
}

/// A colour of the theme set by hand: a picker showing it, and Reset while it is one's own.
function ownColour(name) {
  const colours = draft.appearance.colours;
  const input = el("input", { type: "color" });
  input.value = colours[name] ? hex(colours[name]) : themeColour(name);
  input.oninput = () => ((colours[name] = unhex(input.value)), edited());
  input.onchange = () => show();
  const reset = el("button", { className: "plain link", title: "Back to the theme's colour" }, "Reset");
  reset.onclick = () => (delete colours[name], edited(), show());
  return el("div", { className: "pick" }, input, ...(colours[name] ? [reset] : []));
}

/// The accents to pick from. All are read on dark themes and light ones.
const ACCENTS = [
  ["Blue", [59, 142, 234]],
  ["Teal", [20, 163, 163]],
  ["Green", [63, 164, 91]],
  ["Yellow", [217, 165, 20]],
  ["Orange", [232, 119, 46]],
  ["Red", [229, 83, 75]],
  ["Pink", [230, 103, 175]],
  ["Purple", [160, 113, 232]],
  ["Grey", [138, 143, 152]],
];

/// The accent: the theme's own, one of `ACCENTS`, or any colour from the picker.
function accentSwatches() {
  const look = draft.appearance;
  const own = look.colours.accent;
  const swatch = (label, on, pick, ...children) => {
    const button = el("button", { className: `swatch${on ? " on" : ""}`, title: label, ariaLabel: label }, ...children);
    button.setAttribute("aria-pressed", on);
    button.onclick = () => (pick(), edited(), show());
    return button;
  };
  const themes = swatch("The theme's own", !own, () => delete look.colours.accent, symbol("lucide/rotate-ccw"));
  themes.dataset.theme = look.theme === "custom" ? look.base : look.theme;
  const ready = ACCENTS.map(([label, colour]) => {
    const button = swatch(label, !!own && hex(own) === hex(colour), () => (look.colours.accent = [...colour]));
    button.style.setProperty("--swatch", hex(colour));
    return button;
  });
  const picked = !!own && !ACCENTS.some(([, colour]) => hex(colour) === hex(own));
  const input = el("input", { type: "color", title: "Custom…", ariaLabel: "Custom accent" });
  input.value = own ? hex(own) : themeColour("accent");
  const custom = el("label", { className: `swatch${picked ? " on" : ""}` }, symbol("lucide/pipette"), input);
  if (picked) custom.style.setProperty("--swatch", hex(own));
  input.oninput = () => {
    look.colours.accent = unhex(input.value);
    custom.style.setProperty("--swatch", input.value);
    edited();
  };
  input.onchange = () => show();
  return el("div", { className: "swatches" }, themes, ...ready, custom);
}

const COLOUR_NAMES = [
  ["back", "Background"],
  ["panel", "Panels"],
  ["edge", "Lines"],
  ["text", "Text"],
  ["weak", "Quiet text"],
  ["button", "Buttons"],
  ["select", "Picked"],
  ["voice", "Voice"],
  ["warn", "Warnings"],
];

/// Every colour of the Custom theme but the accent, which goes with any theme.
function ownColours() {
  const colours = draft.appearance.colours;
  const box = el(
    "div",
    { className: "own-colours tall" },
    el("div", { className: "grid" }, ...COLOUR_NAMES.flatMap(([name, label]) => [el("label", {}, label), ownColour(name)])),
  );
  if (COLOUR_NAMES.some(([name]) => colours[name])) {
    const all = el("button", { className: "plain link" }, "Reset all");
    all.onclick = () => {
      for (const [name] of COLOUR_NAMES) delete colours[name];
      edited();
      show();
    };
    box.append(all);
  }
  return box;
}

/// A font by name: typed, or picked from those installed. The box shows the name in its font.
function fontPick(get, set, placeholder) {
  let list = $("fonts");
  if (!list) {
    list = el("datalist", { id: "fonts" }, ...meta.fonts.map((name) => el("option", { value: name })));
    document.body.append(list);
  }
  const input = el("input", { type: "text", placeholder, spellcheck: false });
  input.setAttribute("list", "fonts");
  input.value = get();
  const face = () => (input.style.fontFamily = input.value ? `"${input.value.replace(/["\\]/g, "")}", var(--ui-font)` : "");
  face();
  input.oninput = () => (set(input.value.trim()), face(), edited());
  return input;
}

/// What a seat is given when it is added to a conversation: its own name and voice, or ones
/// picked for it from the voices ticked here.
function autoSection() {
  const auto = draft.auto;
  const off = auto.when === "never";
  const out = new Set(auto.excluded);
  const all = [...BEST_VOICES.filter((voice) => meta.voices.includes(voice)), ...meta.voices.filter((voice) => !BEST_VOICES.includes(voice))];
  // The list keeps a voice whose file is gone for now, and is otherwise in the files' order.
  const exclude = (voices, away) => {
    for (const voice of voices) away ? out.add(voice) : out.delete(voice);
    auto.excluded = [...out].sort();
  };
  const boxes = el("div", { className: "voices" });
  const best = all.filter((voice) => BEST_VOICES.includes(voice));
  const others = all.filter((voice) => !BEST_VOICES.includes(voice));
  for (const [label, group] of [["Recommended", best], ["Others", others]]) {
    if (!group.length) continue;
    boxes.append(el("span", { className: "group" }, label));
    for (const voice of group) {
      const box = check(() => !out.has(voice), (on) => exclude([voice], !on), voiceLabel(voice));
      box.style.color = voiceColour(voice);
      boxes.append(box);
    }
  }
  // A group is ticked while any of its voices is: unticking it takes them all out.
  const group = (label, at, letter) => {
    const voices = all.filter((voice) => voice.split("_")[0]?.[at] === letter);
    const box = check(() => voices.some((voice) => !out.has(voice)), (on) => exclude(voices, !on), label);
    box.querySelector("input").disabled = !voices.length;
    return box;
  };
  const groups = el("div", { className: "pick" }, group("American", 0, "a"), group("British", 0, "b"), group("Female", 1, "f"), group("Male", 1, "m"));
  const left = all.filter((voice) => !out.has(voice)).length;
  const pool = el("div", { className: "pool" }, groups, boxes, el("span", { className: "weak" }, `${left} of ${all.length} voices`));
  const names = choice(...bind(auto, "name"), [
    ["voice", "The voice's name: Bella"],
    ["agent", "The seat's and the voice's: Claude Bella"],
    ["random", "A name at random, to match the voice"],
    ["numbered", "The seat's with a number: Claude 2"],
  ]);
  const rest = grid(["New names", names, "A name somebody has still gets a number."], ...(pluginSet("voice") ? [["Voices to pick from", pool, "With all of them in use, two seats share one."]] : []));
  rest.classList.toggle("disabled", off);
  if (rest.children[2]) rest.children[2].className = "term top";
  return [
    grid([
      "Name and voice",
      choice(...bind(auto, "when"), [
        ["never", "Its own; a name that is taken gets a number"],
        ["clash", "New ones when its own are taken"],
        ["always", "Always new ones"],
      ]),
      "Its own are the ones on the agent's page.",
    ], [
      "Colour",
      check(() => auto.colour, (on) => (auto.colour = on), "A colour at random"),
      "One unlike the others in the conversation, in place of the agent's own.",
    ]),
    rest,
  ];
}

/// Ask `question`, then `act`. The box can outlive what it asks about: another conversation opened
/// closes the settings under it, and what is removed goes by its place in them.
function askRemove(question, act, label = "Remove") {
  const of = draft;
  askDelete(question, () => draft === of && act(), label);
}

/// A trash button that asks first. `question` is a function, read at the click: names are edited
/// on the same page.
function confirming(title, question, act, label) {
  const button = el("button", { className: "drop danger", title }, symbol("trash"));
  button.onclick = () => askRemove(question(), act, label);
  return button;
}

/// What is asked before an agent, and a preset or snippet, is removed: in its list and on its page.
const dropAgent = (seat) => `Remove ${seat.name} from the table? Conversations it is in keep it.`;
const dropKept = (kind, item) => `Remove the ${kind} “${keptName(item)}”?`;

/// The name itself, or with the first number that makes it one no seat has: "Claude 2".
function freeName(name) {
  const taken = new Set(draft.seat.map((seat) => plainOf(seat.name)));
  for (let n = 1; ; n++) {
    const tried = n === 1 ? name : `${name} ${n}`;
    if (!taken.has(plainOf(tried))) return tried;
  }
}

/// The table a seat's replies go to, as `Providers::for_seat` finds it: the one it picks, the
/// one named after it, then its agent's; an Ollama seat with none talks to this computer.
function serverOf(seat) {
  const find = (named) => meta.servers.find((server) => plainOf(server.table) === plainOf(named))?.table;
  if (seat.provider) return find(seat.provider) ? { table: find(seat.provider) } : { missing: seat.provider };
  const table = find(seat.name) ?? find(seat.agent);
  if (table) return { table };
  return seat.agent === "ollama" ? { local: true } : { missing: seat.agent };
}

/// The tag every agent has without its being typed: where its replies come from. "CLI" for the
/// three CLIs, else the server's name (its table's when it has none).
function serverTag(seat) {
  if (["claude", "gpt", "grok"].includes(seat.agent)) return "CLI";
  const found = serverOf(seat);
  if (found.local) return "Ollama";
  // A server not in providers.toml yet: by its agent's name when it is named after that agent.
  if (found.missing)
    return found.missing === seat.agent ? meta.agents.find((fresh) => fresh.agent === seat.agent)?.name ?? found.missing : found.missing;
  const server = meta.servers.find((server) => server.table === found.table);
  return server.name.trim() || server.table;
}
/// An agent's tags with its server's, for narrowing and grouping.
const agentTags = (seat) => [...(seat.tags ?? []), serverTag(seat)];

/// Where a seat's replies come from, for the grouped Agents list: a heading and its place
/// among them. The CLIs come first, then the servers as providers.toml has them.
function groupOf(seat) {
  if (["claude", "gpt", "grok"].includes(seat.agent)) return { label: "CLIs", at: -1 };
  const found = serverOf(seat);
  if (found.local) return { label: "Ollama on this computer", at: meta.servers.length };
  if (found.missing) return { label: `[${found.missing}] · not in providers.toml`, at: meta.servers.length + 1 };
  const at = meta.servers.findIndex((server) => server.table === found.table);
  const server = meta.servers[at];
  const name = server.name.trim();
  const label = name && plainOf(name) !== plainOf(server.table) ? `${name} · [${server.table}]` : `[${server.table}]`;
  return { label: label + (server.enabled ? "" : " · off"), at };
}

/// What a seat's Agent list offers: the CLIs, each server in providers.toml, Ollama on this
/// computer while no table is named after it, and the seat's own server when it is missing.
/// `now` says whether the seat, with `found` from `serverOf`, is that one.
function sourcesOf(found) {
  const cli = meta.agents
    .filter((fresh) => !fresh.provider && ["claude", "gpt", "grok"].includes(fresh.agent))
    .map((fresh) => ({ label: fresh.name, agent: fresh.agent, now: (seat) => seat.agent === fresh.agent }));
  // A table named after an agent is that agent's; one at Ollama's port shows its logo too.
  const agentOf = (server) =>
    ["gemini", "deepseek", "ollama"].find((agent) => agent === plainOf(server.table)) ?? (/:11434\b/.test(server.url) ? "ollama" : "custom");
  const servers = meta.servers.map((server) => {
    const name = server.name.trim();
    const label = (name && plainOf(name) !== plainOf(server.table) ? `${name} · [${server.table}]` : `[${server.table}]`) + (server.enabled ? "" : " · off");
    return { label, agent: agentOf(server), provider: server.table, server: true, now: () => found.table === server.table };
  });
  const local = meta.servers.some((server) => plainOf(server.table) === "ollama")
    ? []
    : [{ label: "Ollama on this computer", agent: "ollama", server: true, now: () => !!found.local }];
  const missing = found.missing
    ? [{ label: `[${found.missing}] · not in providers.toml`, agent: null, provider: null, server: true, now: () => true }]
    : [];
  return [...cli, ...servers, ...local, ...missing];
}

/// The models each server offers, by table ("" for Ollama on this computer): asked once each.
const listed = new Map();

/// The Model box of a seat. For a seat with a server, a list of the models the server has, with
/// a button to ask again; while that list cannot be had, a box to type one in.
function modelPick(seat, api, changed) {
  if (!api) {
    const typed = text(...bind(seat, "model"), CLI_DEFAULT);
    const { box, hint } = cliModels(seat.agent, typed, CLI_DEFAULT, true, () => seat.model ?? "", (id) => ((seat.model = id), edited(), changed?.()));
    return el("div", { className: "stack" }, box, hint, cliLogin(seat.agent));
  }
  const found = serverOf(seat);
  const fallback = found.table ? meta.servers.find((server) => server.table === found.table)?.model.trim() : "";
  const standard = fallback ? `The default · ${fallback}` : "No default: pick one";
  const typed = text(...bind(seat, "model"), standard);
  if (found.missing) return typed;
  const key = found.table ?? "";
  const again = el("button", { title: "Ask the server again for its models" }, symbol("refresh-cw"));
  const box = el("div", { className: "pick" }, typed, again);
  const hint = el("div", { className: "hint" }, el("span", { className: "weak" }, "Asking the server for its models…"));
  const fill = () => {
    if (!listed.has(key)) listed.set(key, invoke("list_models", { seat }));
    listed.get(key).then(
      (names) => {
        if (!names.length) return hint.replaceChildren(el("span", { className: "weak" }, "The server lists no models."));
        const pick = el("select");
        pick.append(el("option", { value: "", selected: !seat.model }, standard));
        for (const name of names) pick.append(el("option", { value: name, selected: name === seat.model }, name));
        if (seat.model && !names.includes(seat.model)) {
          pick.append(el("option", { value: seat.model, selected: true }, `${seat.model} · not on the server`));
        }
        pick.onchange = () => ((seat.model = pick.value), edited(), changed?.());
        box.replaceChildren(pick, again);
        hint.replaceChildren();
      },
      (error) => {
        listed.delete(key);
        box.replaceChildren(typed, again);
        hint.replaceChildren(el("span", { className: "bad" }, `No list of models: ${error}`));
      },
    );
  };
  again.onclick = () => {
    listed.delete(key);
    hint.replaceChildren(el("span", { className: "weak" }, "Asking the server for its models…"));
    fill();
  };
  fill();
  return el("div", { className: "stack" }, box, hint);
}

const CLI_DEFAULT = "The CLI's own default";

/// What a CLI is signed in with, by the name the app gives it (`Login`).
const LOGINS = {
  subscription: "Signed in with: Claude subscription",
  console: "Signed in with: API key (Console)",
  variable: "Signed in with: API key (ANTHROPIC_API_KEY)",
  helper: "Signed in with: API key (apiKeyHelper)",
  token: "Signed in with: a token",
  cloud: "Signed in with: another cloud provider",
};

/// A line that says what an agent's CLI is signed in with, empty until it has answered and where it does not say.
function cliLogin(agent) {
  const line = el("div", { className: "hint" });
  if (agent !== "claude") return line;
  invoke("cli_login", { agent }).then(
    (login) => {
      if (login === "none") line.replaceChildren(el("span", { className: "bad" }, "Not signed in. Run ", el("code", {}, "claude auth login"), " in a terminal."));
      else if (LOGINS[login]) line.replaceChildren(el("span", { className: "weak" }, LOGINS[login]));
    },
    () => {},
  );
  return line;
}

/// A list of the models an agent's CLI has, with a button to ask again, and under it a line that
/// says how that goes. `typed` is the box to write one in: there until the CLI has answered, when it
/// cannot, and for Another…, since a CLI takes names it does not list. `named` adds which model the
/// default is. The app keeps what a CLI said, so asking is quick but for the first time.
function cliModels(agent, typed, standard, named, current, picked) {
  const again = el("button", { title: "Ask the CLI again for its models" }, symbol("refresh-cw"));
  const box = el("div", { className: "pick" }, typed, again);
  const hint = el("div", { className: "hint" });
  const fill = (anew) => {
    hint.replaceChildren(el("span", { className: "weak" }, "Asking the CLI for its models…"));
    invoke("cli_models", { agent, again: anew }).then(
      (offered) => {
        hint.replaceChildren();
        // Not taken away while it is written in.
        if (document.activeElement === typed) return;
        const model = current();
        const ids = offered.models.map(({ id }) => id);
        const pick = el("select");
        pick.append(el("option", { value: "", selected: !model }, named && offered.default ? `${standard} · ${offered.default}` : standard));
        for (const { id, label } of offered.models) pick.append(el("option", { value: id, selected: id === model }, label));
        if (model && !ids.includes(model)) pick.append(el("option", { value: model, selected: true }, `${model} · not listed`));
        const another = el("option", {}, "Another…");
        pick.append(another);
        pick.onchange = () => {
          if (!another.selected) return picked(pick.value);
          typed.value = current();
          box.replaceChildren(typed, again);
          typed.focus();
        };
        box.replaceChildren(pick, again);
      },
      (error) => {
        box.replaceChildren(typed, again);
        hint.replaceChildren(el("span", { className: "bad" }, `No list of models: ${error}`));
      },
    );
  };
  again.onclick = () => fill(true);
  fill(false);
  return { box, hint };
}

/// What Ollama says a model can do, by server table and model: asked once each. Nothing for a
/// seat of another agent, whose server is never asked, or when it could not be asked.
const able = new Map();
function abilitiesOf(seat) {
  const found = serverOf(seat);
  if (seat.agent !== "ollama" || found.missing) return Promise.resolve(null);
  const key = `${found.table ?? ""}\n${seat.model ?? ""}`;
  if (!able.has(key)) {
    const asked = invoke("model_abilities", { seat }).catch(() => (able.delete(key), null));
    able.set(key, asked);
  }
  return able.get(key);
}

/// The most tokens a seat's model takes, where its CLI or server says. Not kept: a reply or a
/// loaded model may have told more since.
const capacityOf = (seat) => invoke("model_capacity", { seat }).catch(() => null);

/// A server's page is called by its place in the list, "server-0"; a new one is "server-new".
/// The Test button of a server or connector in its list: `run` answers whether it works and
/// what was said, which shows on the button and, with its name, in `failed` under the list.
function testButton(name, title, failed, run) {
  const test = el("button", { title }, symbol("plug"), "Test");
  test.onclick = async () => {
    test.disabled = true;
    test.lastChild.textContent = "Testing…";
    const [ok, said] = await run();
    test.disabled = false;
    test.lastChild.textContent = ok ? "Works" : "Failed";
    test.className = ok ? "good" : "bad";
    test.title = said;
    failed.className = ok ? "good" : "bad";
    failed.textContent = `[${name}] ${said}`;
  };
  return test;
}

const serverKey = (i) => `server-${i}`;
const serverAt = (key) => (key === "server-new" ? meta.servers.length : key.startsWith("server-") ? Number(key.slice(7)) : -1);
/// The server being edited: a copy, written to providers.toml only by its Save button.
let editing = null;

/// Servers to start a new one from: table, label, icon, address, and for the makers of Claude,
/// GPT and Grok the format they speak and what a seat of theirs is called, so it is not taken
/// for the CLI's. A model is never guessed.
const PRESETS = [
  ["anthropic", "Claude (Anthropic)", "brands/claude", "https://api.anthropic.com/v1", "messages", "Claude API"],
  ["openai", "GPT (OpenAI)", "brands/openai", "https://api.openai.com/v1", "responses", "GPT API"],
  ["xai", "Grok (xAI)", "brands/grok", "https://api.grok.com/v1", "responses", "Grok API"],
  ["gemini", "Gemini", "gemini", "https://generativelanguage.googleapis.com/v1beta/openai"],
  ["deepseek", "DeepSeek", "deepseek", "https://api.deepseek.com"],
  ["ollama", "Ollama", "ollama", "http://localhost:11434/v1"],
  ["lmstudio", "LM Studio", "custom", "http://localhost:1234/v1"],
  ["openwebui", "Open WebUI", "custom", "http://localhost:3000/api"],
  ["", "Another server", "custom", ""],
];

function editServer(i, fresh) {
  editing = fresh ?? structuredClone(meta.servers[i]);
  page = fresh ? "server-new" : serverKey(i);
  show();
}

/// Write the list to providers.toml and take back what it now holds. An error is returned.
async function saveServers(list) {
  const sent = list.map(sendableServer);
  const problem = await invoke("save_servers", { servers: sent }).then(() => null, String);
  if (problem) return problem;
  const fresh = await invoke("settings");
  meta.servers = fresh.servers;
  meta.agents = fresh.agents;
  listed.clear();
  showSaved();
  return null;
}

/// What of a server is sent: its key only when a new one was typed.
const sendableServer = ({ table, was, name, url, model, tools, key, headers, enabled, alternate, api }) => ({ table, was, name, url, model, tools, key, headers, enabled, alternate, api });

/// The models of a server as it stands, saved or not. Reaching it at all is the test of it.
const serverModels = (server) => invoke("server_models", { server: sendableServer(server) });

/// What a test of a server found, in a few words.
const tested = (names) => (names.length ? `Reached it: ${names.length} model${names.length === 1 ? "" : "s"}.` : "Reached it, but it lists no models.");

/// The models the server being edited offers, asked once per opening of its page.
const serverListed = new WeakMap();

/// The logo of a server that is the maker's own for Claude, GPT or Grok, by its address, as
/// `Provider::maker` knows them. "" for any other.
const MAKERS = { "api.anthropic.com": "brands/claude", "api.openai.com": "brands/openai", "api.grok.com": "brands/grok", "api.x.ai": "brands/grok" };
const makerIcon = (server) => MAKERS[/^https?:\/\/([^/:]+)/i.exec((server?.url ?? "").trim())?.[1].toLowerCase()] ?? "";

/// The icon of a server: its maker's, or its agent's when it is named after one.
const serverIcon = (server) => makerIcon(server) || (["gemini", "deepseek", "ollama"].includes(server.table) ? server.table : "custom");

function serversPage() {
  const rows = el("div", { className: "grid servers" });
  const failed = el("p", { className: "bad" });
  const { shown, above } = unhidden("server", meta.servers, (server) => !server.enabled, (server) => server.table);
  meta.servers.forEach((server, i) => {
    if (!shown.includes(server)) return;
    const label = el("span", { className: "named" }, symbol(serverIcon(server)), `[${server.table}]`);
    if (!server.enabled) label.classList.add("weak");
    const on = listSwitch(server.enabled, label, `Offered under Add a seat: [${server.table}]`, async (v) => {
      const problem = await saveServers(meta.servers.map((each, at) => (at === i ? { ...each, enabled: v } : each)));
      if (problem) failed.textContent = problem;
      else if (!v) justHidden.add(`server ${server.table}`);
      show();
    });
    const named = el("span", {}, server.name || "");
    const url = el("span", { className: "weak url", title: server.url }, server.url);
    // A gateway's key is often a header instead: "No key" alone would read as unset.
    const empty = server.headers.filter((h) => !h.set).map((h) => h.name);
    // A key or header that is ${NAME} says which variable, and whether the app has it.
    const from = (name) => (name ? ` from \${${name}}` : "");
    const listed = server.headers.map((h) => `${h.name}${from(h.from)}`).join(", ");
    const sent = server.has_key ? `Key set${from(server.key_from)}` : server.headers.length ? `Header ${listed}` : "No key";
    const unset = [...(server.key_unset ? [server.key_from] : []), ...server.headers.filter((h) => h.unset).map((h) => h.from)];
    const key = empty.length
      ? noValue(empty)
      : unset.length
        ? el("span", { className: "bad missing", title: `Not set for the app, the user or the system: ${unset.join(", ")}` }, `\${${unset.join("}, ${")}} not set`)
        : el("span", { className: server.has_key || server.headers.length ? "good" : "weak", title: sent }, sent);
    const more = el("button", { title: `Address, key and model of [${server.table}]` }, symbol("settings"), "Edit");
    more.onclick = () => editServer(i);
    const drop = confirming(`Remove [${server.table}] from providers.toml`, () => `Remove [${server.table}] from providers.toml?`, async () => {
      const problem = await saveServers(meta.servers.filter((_, at) => at !== i));
      if (problem) failed.textContent = problem;
      show();
    });
    const test = testButton(server.table, `See whether [${server.table}] answers, with its key`, failed, () =>
      serverModels(server).then((names) => [true, tested(names)], (error) => [false, String(error)]),
    );
    rows.append(on, state(server.enabled, "Hidden"), named, url, key, test, more, drop);
  });
  const taken = new Set(meta.servers.map((server) => server.table));
  const add = adder(
    PRESETS.map(([table, label, icon]) => [table || "other", label, icon]),
    (picked) => {
      const [table, label, , url, api = "chat", called = label] = PRESETS.find(([key]) => (key || "other") === picked);
      let free = table;
      for (let n = 2; free && taken.has(free); n++) free = `${table}${n}`;
      const name = table && !["gemini", "deepseek", "ollama"].includes(table) ? called : "";
      editServer(-1, { table: free, was: "", name, url, model: "", tools: "sent", has_key: false, headers: [], enabled: true, alternate: false, api });
    },
    false,
    "Add a server",
  );
  return [
    headed(
      "h2",
      "Servers",
      "Where Gemini, DeepSeek, Ollama and Custom seats send their replies' requests: Claude, GPT and Grok through their makers' APIs, paid for by a key, or any server that speaks OpenAI's chat completions. " +
        "Kept in providers.toml. Keys are written there and never shown again. An unticked one is hidden from this list and its seats from Add a seat, but they keep replying where they sit.",
    ),
    ...above,
    meta.servers.length ? rows : el("p", { className: "weak" }, "No servers yet. An Ollama seat talks to Ollama on this computer without one."),
    el("div", { className: "pick add" }, el("span", { className: "weak" }, "Add a server"), add),
    failed,
  ];
}

/// A box for a value that is written by a Save button, not as it is typed.
const field = (get, set, placeholder = "", type = "text") => {
  const input = el("input", { type, placeholder, spellcheck: false, autocomplete: "off" });
  input.value = get();
  input.oninput = () => set(input.value);
  return input;
};
/// A box for a key or a header's value, which is never shown: only whether there is one.
/// A value that is only ${NAME} comes from that environment variable: its name is no secret.
/// What an empty value box says for a header in the file with no value, as after an import
/// without keys.
const NO_VALUE = "No value: type one, or ${NAME} for an environment variable";

/// Headers with no value, for a row of a list: named when few, counted when many. The names
/// are in its title either way.
const noValue = (names) =>
  el(
    "span",
    { className: "bad missing", title: `No value, type them on its page: ${names.join(", ")}` },
    names.length > 2 ? `No value: ${names.length} headers` : `No value: ${names.join(", ")}`,
  );

/// A value box marked as missing its value.
function missing(box, is) {
  if (is) box.classList.add("missing");
  return box;
}

const secret = (had, from, set, none = "None", unset = false) =>
  missing(
    field(() => "", (v) => set(v || undefined), had ? `${from ? `From \${${from}}${unset ? ", not set" : ""}` : "Set"} · type a new one to replace it` : none, "password"),
    had && unset,
  );

/// One server's page. Nothing is written until Save.
function serverPage(i) {
  const server = editing;
  const isNew = i >= meta.servers.length;
  const key = secret(server.has_key && server.key === undefined, server.key_from, (v) => (server.key = v), "None", server.key_unset);
  const forget = el("button", { className: "danger", title: "Remove the key from providers.toml" }, symbol("x"), "Remove");
  forget.onclick = () => ((server.key = ""), (server.has_key = false), show());

  const tools = el("select");
  for (const [value, label] of [
    ["sent", "In the request, as OpenAI's servers take them"],
    ["text", "Described in what the model is told"],
    ["none", "None: its seats get no connectors"],
  ]) {
    tools.append(el("option", { value, selected: server.tools === value }, label));
  }
  tools.onchange = () => (server.tools = tools.value);

  const format = el("select");
  for (const [value, label] of [
    ["chat", "Chat completions: most servers"],
    ["messages", "Messages: Anthropic"],
    ["responses", "Responses: OpenAI and xAI"],
  ]) {
    format.append(el("option", { value, selected: (server.api ?? "chat") === value }, label));
  }
  format.onchange = () => (server.api = format.value);

  const headers = el("div", { className: "stack" });
  server.headers.forEach((header, at) => {
    const there = isNew ? undefined : meta.servers[i]?.headers.find((h) => h.name === header.name);
    const kept = header.value === undefined && Boolean(there?.set);
    const hint = there && !there.set ? NO_VALUE : "Value, or ${NAME} for an environment variable";
    const drop = el("button", { className: "danger", title: "Remove this header" }, symbol("x"));
    drop.onclick = () => (server.headers.splice(at, 1), show());
    headers.append(
      el(
        "div",
        { className: "pick header" },
        field(...bind(header, "name"), "Name, such as apikey"),
        missing(secret(kept, header.from, (v) => (header.value = v), hint, header.unset), header.value === undefined && there && !there.set),
        drop,
      ),
    );
  });
  const more = el("button", {}, symbol("plus"), "Add a header");
  more.onclick = () => (server.headers.push({ name: "" }), show());
  headers.append(el("div", {}, more));

  // The Model box lists what the server offers once it is reached; until then it is typed in.
  const typed = field(...bind(server, "model"), "set in each seat");
  const again = el("button", { title: "Ask the server again for its models" }, symbol("refresh-cw"));
  const modelBox = el("div", { className: "pick" }, typed, again);
  const modelHint = el("div", { className: "hint" });
  const failed = el("p", { className: "bad" });
  const ask = (fresh) => {
    if (fresh || !serverListed.has(server)) serverListed.set(server, serverModels(server));
    modelHint.replaceChildren(el("span", { className: "weak" }, "Asking the server for its models…"));
    return serverListed.get(server).then(
      (names) => {
        modelHint.replaceChildren();
        if (!names.length) return (modelBox.replaceChildren(typed, again), names);
        const pick = el("select");
        pick.append(el("option", { value: "", selected: !server.model }, "None: set in each seat"));
        for (const name of names) pick.append(el("option", { value: name, selected: name === server.model }, name));
        if (server.model && !names.includes(server.model)) {
          pick.append(el("option", { value: server.model, selected: true }, `${server.model} · not on the server`));
        }
        pick.onchange = () => (server.model = pick.value);
        modelBox.replaceChildren(pick, again);
        return names;
      },
      (error) => {
        serverListed.delete(server);
        modelBox.replaceChildren(typed, again);
        modelHint.replaceChildren(el("span", { className: "bad" }, `No list of models: ${error}`));
        throw error;
      },
    );
  };
  again.onclick = () => ask(true).catch(() => {});
  if (server.url) ask(false).catch(() => {});

  const test = el("button", { title: "See whether the server answers, with the address, key and headers above" }, symbol("plug"), "Test");
  test.onclick = async () => {
    test.disabled = true;
    failed.className = "weak";
    failed.textContent = "Testing…";
    await ask(true).then(
      (names) => ((failed.className = "good"), (failed.textContent = tested(names))),
      (error) => ((failed.className = "bad"), (failed.textContent = String(error))),
    );
    test.disabled = false;
  };

  const offered = el("input", { type: "checkbox", checked: server.enabled });
  offered.onchange = () => (server.enabled = offered.checked);
  const turns = el("input", { type: "checkbox", checked: Boolean(server.alternate) });
  turns.onchange = () => (server.alternate = turns.checked);

  const save = el("button", { className: "accent" }, symbol("check"), "Save");
  save.onclick = async () => {
    const list = meta.servers.map((each) => ({ ...each, key: undefined }));
    list[i] = server;
    save.disabled = true;
    const problem = await saveServers(list);
    save.disabled = false;
    if (problem) return (failed.textContent = problem);
    editing = null;
    up("servers");
  };
  const leave = () => ((editing = null), up("servers"));
  const back = backTo("Servers", leave);
  const cancel = el("button", {}, symbol("x"), "Cancel");
  cancel.onclick = leave;

  return [
    back,
    el("h2", {}, symbol(serverIcon(server)), isNew ? "New server" : `[${server.was}]`),
    grid(
      ["Table", field(...bind(server, "table"), "such as openrouter"), "Its [name] in providers.toml. A seat named the same uses it."],
      ["Name", field(...bind(server, "name"), "the table's name"), "What a new seat of it is called under Add a seat."],
      ["Address", field(...bind(server, "url"), "https://api.example.com/v1"), "Up to, but not including, /chat/completions, /messages or /responses."],
      ["Format", format, "What the server speaks. Anthropic, OpenAI and xAI also take chat completions, but there Claude shows no thinking and new GPT models take no tools."],
      ["Key", el("div", { className: "pick" }, key, ...(server.has_key ? [forget] : [])), "Sent as Authorization: Bearer. ${NAME} reads it from that environment variable. Leave it empty for a server that asks for none."],
      ["Model", el("div", { className: "stack" }, modelBox, modelHint), "For a seat whose own Model box is empty."],
      ["Tools", tools, "How its seats get their connectors' tools. Some servers fail on a request that carries any."],
      ["Messages", el("label", { className: "check" }, turns, "In turns"), "A seat's own lines are sent as the assistant's and the rest as the user's, in place of one message with the transcript. Helps a small model tell its lines from the others'."],
      ["Headers", headers, "Sent with every request, such as a gateway's own key."],
      ["Add a seat", el("label", { className: "check" }, offered, "Offered"), "Off hides its seats from Add a seat and Add an agent. Seats already in a conversation keep replying."],
    ),
    el("div", { className: "pick add" }, save, test, cancel),
    failed,
  ];
}

/// A connector's page is called by its place in the list, "connector-0"; a new one is "connector-new".
const connectorKey = (i) => `connector-${i}`;
const connectorAt = (key) =>
  key === "connector-new" ? meta.connectors.length : key.startsWith("connector-") ? Number(key.slice(10)) : -1;
/// The connector being edited: a copy, written to connectors.toml only by its Save button.
let linking = null;
/// What the server of the connector being edited said when it was last asked for its tools.
const probed = new WeakMap();

/// A copy of a connector to edit. Each header it has is in the file, where its value stays
/// unless a new one is typed.
function editable(link) {
  const copy = structuredClone(link);
  for (const header of [...copy.headers, ...copy.seats.flatMap((seat) => seat.headers)]) header.kept = header.set;
  return copy;
}

function editConnector(i, fresh) {
  linking = fresh ?? editable(meta.connectors[i]);
  page = fresh ? "connector-new" : connectorKey(i);
  show();
}

/// What of a connector is sent: a header's value only when a new one was typed.
const sendableHeader = ({ name, value }) => ({ name, value });
const sendableLink = (link) => ({
  name: link.name,
  was: link.was,
  url: link.url,
  tools: link.tools,
  default: link.default,
  hidden: !!link.hidden,
  headers: link.headers.map(sendableHeader),
  seats: link.seats.map(({ table, was, headers }) => ({ table, was, headers: headers.map(sendableHeader) })),
});

/// Write the list to connectors.toml and take back what it now holds. An error is returned.
async function saveConnectors(list) {
  const problem = await invoke("save_connectors", { connectors: list.map(sendableLink) }).then(() => null, String);
  if (problem) return problem;
  meta.connectors = (await invoke("settings")).connectors;
  showSaved();
  return null;
}

/// Ask a connector's server, as it stands here, for its tools: once with the headers of each
/// seat or agent it lets in. Reaching it at all is the test of it. [whether all did, in words].
async function probe(link) {
  const found = await invoke("connector_tools", { connector: sendableLink(link) }).catch((error) => String(error));
  if (typeof found === "string") return { tools: [], said: [false, found] };
  const failed = found.tables.filter(([, why]) => why);
  const n = found.tools.length;
  // Tables that failed alike are named together.
  const whys = new Map();
  for (const [table, why] of failed) whys.set(why, [...(whys.get(why) ?? []), table].filter(Boolean));
  const said = failed.length
    ? [false, [...whys].map(([why, tables]) => (tables.length ? `${tables.join(", ")}: ${why}` : why)).join(" · ")]
    : [true, n ? `Reached it: ${n} tool${n === 1 ? "" : "s"}.` : "Reached it, but it has no tools."];
  return { tools: found.tools, said };
}

/// A connector's seat table, with the icon and colour of the seat named so, else of one using
/// that server, else of the agent of that name; else a server's icon in the text colour. The
/// name shows on hover.
function tableLabel(table) {
  const seats = [...(cast ?? []), ...(draft?.seat ?? [])];
  const seat =
    seats.find((s) => plainOf(s.name) === plainOf(table)) ??
    seats.find((s) => plainOf(s.provider) === plainOf(table)) ??
    meta.agents.find((fresh) => fresh.agent === plainOf(table) || plainOf(fresh.provider) === plainOf(table));
  const label = el("span", { className: "named", title: table }, symbol(seat ? iconOf(seat) : "custom"));
  if (seat?.colour) label.style.color = rgb(seat.colour);
  return label;
}

function connectorsPage() {
  const rows = el("div", { className: "grid servers" });
  const failed = el("p", { className: "bad" });
  const { shown, above } = unhidden("connector", meta.connectors, (link) => link.hidden, (link) => link.name);
  meta.connectors.forEach((link, i) => {
    if (!shown.includes(link)) return;
    const label = el("span", { className: "named" }, symbol("plug"), `[${link.name}]`);
    if (!link.default || link.hidden) label.classList.add("weak");
    const on = listSwitch(link.default, label, `On in new conversations: [${link.name}]`, async (v) => {
      const problem = await saveConnectors(meta.connectors.map((each, at) => (at === i ? { ...each, default: v } : each)));
      if (problem) failed.textContent = problem;
      show();
    });
    const tools = el("span", { title: link.tools.join(", ") }, `${link.tools.length} tool${link.tools.length === 1 ? "" : "s"}`);
    const url = el("span", { className: "weak url", title: link.url }, link.url);
    const who = link.seats.map((seat) => tableLabel(seat.table));
    const empty = [
      ...link.headers.filter((h) => !h.set).map((h) => h.name),
      ...link.seats.flatMap((seat) => seat.headers.filter((h) => !h.set).map((h) => `${h.name} (${seat.table})`)),
    ];
    const open = empty.length
      ? noValue(empty)
      : who.length
        ? el("span", { className: "who" }, ...who)
        : el("span", { className: "weak" }, "Nobody");
    const more = el("button", { title: `Address, tools and headers of [${link.name}]` }, symbol("settings"), "Edit");
    more.onclick = () => editConnector(i);
    const drop = confirming(`Remove [${link.name}] from connectors.toml`, () => `Remove [${link.name}] from connectors.toml?`, async () => {
      const problem = await saveConnectors(meta.connectors.filter((_, at) => at !== i));
      if (problem) failed.textContent = problem;
      show();
    });
    const test = testButton(link.name, `See whether [${link.name}] answers, with each seat's headers`, failed, async () => (await probe(link)).said);
    rows.append(on, state(link.default && !link.hidden, link.hidden ? "Hidden" : "Off by default"), tools, url, open, test, more, drop);
  });
  const add = el("button", {}, symbol("plus"), "Add a connector");
  add.onclick = () => editConnector(-1, { name: "", was: "", url: "", tools: [], default: true, hidden: false, headers: [], seats: [] });
  return [
    headed(
      "h2",
      "Connectors",
      "MCP servers whose tools the seats may use, such as a chess board: only the tools ticked here, and only by the seats let in. " +
        "Kept in connectors.toml. Header values are written there and never shown again. Ticked ones start on in a new conversation; each conversation chooses which are on. One you do not use can be hidden from this list on its page.",
    ),
    ...above,
    meta.connectors.length ? rows : el("p", { className: "weak" }, "No connectors yet."),
    el("div", { className: "buttons ender" }, add),
    failed,
  ];
}

/// One connector's page. Nothing is written until Save.
function connectorPage(i) {
  const link = linking;
  const isNew = i >= meta.connectors.length;
  const found = probed.get(link);
  const failed = el("p", { className: found ? (found.said[0] ? "good" : "bad") : "bad" }, found?.said[1] ?? "");

  const headerRows = (headers, more) => {
    const list = el("div", { className: "stack tall" });
    headers.forEach((header, at) => {
      const drop = el("button", { className: "danger", title: "Remove this header" }, symbol("x"));
      drop.onclick = () => (headers.splice(at, 1), show());
      list.append(
        el(
          "div",
          { className: "pick header" },
          field(...bind(header, "name"), "Name, such as X-Api-Key"),
          missing(
            secret(header.kept && header.value === undefined, header.from, (v) => (header.value = v), header.set === false ? NO_VALUE : "Value, or ${NAME} for an environment variable"),
            header.set === false && header.value === undefined,
          ),
          drop,
        ),
      );
    });
    const add = el("button", {}, symbol("plus"), more);
    add.onclick = () => (headers.push({ name: "" }), show());
    list.append(el("div", {}, add));
    return list;
  };

  // Who may use it: a table each, named after a seat or an agent, with headers of its own.
  const seats = el("div", { className: "stack tall" });
  link.seats.forEach((seat, at) => {
    const drop = el("button", { className: "danger", title: "Take its table out: it may no longer use this connector" }, symbol("x"), "Remove");
    drop.onclick = () => (link.seats.splice(at, 1), show());
    const table = field(...bind(seat, "table"), "a seat's name, or an agent");
    seats.append(el("div", { className: "access" }, el("div", { className: "pick" }, table, drop), headerRows(seat.headers, "Add a header of its own")));
  });
  const taken = new Set(link.seats.map((seat) => seat.table));
  const agents = meta.agents.filter((fresh) => !fresh.provider && !taken.has(fresh.agent));
  const let_in = adder(
    [...agents.map((fresh) => [fresh.agent, `Every ${fresh.name} seat`, fresh.agent]), ["", "One seat, by its name", "user"]],
    (table) => (link.seats.push({ table, was: "", headers: [] }), show()),
    false,
    "Let an agent's seats, or one seat, use this connector",
  );
  seats.append(el("div", { className: "pick add" }, el("span", { className: "weak" }, "Let in"), let_in));

  // The tools: those listed, and once the server was asked, all it has. Only ticked ones are kept.
  const about = new Map(found?.tools ?? []);
  const names = [...new Set([...link.tools, ...about.keys()])];
  const tools = el("div", { className: "tools" });
  for (const name of names) {
    const box = el("input", { type: "checkbox", checked: link.tools.includes(name) });
    box.onchange = () => (link.tools = names.filter((each) => (each === name ? box.checked : link.tools.includes(each))));
    const gone = about.size && !about.has(name);
    tools.append(el("label", { className: "check", title: about.get(name) ?? "" }, box, el("code", {}, name), ...(gone ? [el("span", { className: "weak" }, "not on the server")] : [])));
  }
  const fetch = el("button", { title: "Ask the server what tools it has, with the address and headers on this page" }, symbol("refresh-cw"), "Fetch tools");
  const test = el("button", { title: "See whether the server answers, with each seat's headers" }, symbol("plug"), "Test");
  const ask = (button) => async () => {
    button.disabled = true;
    failed.className = "weak";
    failed.textContent = "Asking the server…";
    probed.set(link, await probe(link));
    if (linking === link) show();
  };
  fetch.onclick = ask(fetch);
  test.onclick = ask(test);
  const all = el("button", { disabled: !names.length }, "All");
  all.onclick = () => ((link.tools = [...names]), show());
  const none = el("button", { disabled: !link.tools.length }, "None");
  none.onclick = () => ((link.tools = []), show());
  let typed = "";
  const byHand = field(() => "", (v) => (typed = v.trim()), "A tool's name");
  const addTool = el("button", {}, symbol("plus"), "Add");
  addTool.onclick = () => typed && !link.tools.includes(typed) && (link.tools.push(typed), show());
  byHand.onkeydown = (e) => {
    if (e.key === "Enter") addTool.onclick();
  };
  const toolBox = el(
    "div",
    { className: "stack tall" },
    el("div", { className: "pick" }, fetch, all, none),
    names.length ? tools : el("span", { className: "weak" }, "None yet. Fetch them from the server, or add one by name."),
    el("div", { className: "pick" }, byHand, addTool),
  );

  const byDefault = el("input", { type: "checkbox", checked: link.default });
  byDefault.onchange = () => (link.default = byDefault.checked);
  const unlisted = el("input", { type: "checkbox", checked: !!link.hidden });
  unlisted.onchange = () => (link.hidden = unlisted.checked);

  const save = el("button", { className: "accent" }, symbol("check"), "Save");
  save.onclick = async () => {
    const list = [...meta.connectors];
    list[i] = link;
    save.disabled = true;
    const problem = await saveConnectors(list);
    save.disabled = false;
    if (problem) return ((failed.className = "bad"), (failed.textContent = problem));
    linking = null;
    up("connectors");
  };
  const leave = () => ((linking = null), up("connectors"));
  const back = backTo("Connectors", leave);
  const cancel = el("button", {}, symbol("x"), "Cancel");
  cancel.onclick = leave;

  return [
    back,
    el("h2", {}, symbol("plug"), isNew ? "New connector" : `[${link.was}]`),
    grid(
      ["Name", field(...bind(link, "name"), "such as chess"), "Its [name] in connectors.toml, and what the models call it. Letters, digits and _."],
      ["Address", field(...bind(link, "url"), "https://example.com/mcp"), "The MCP server, over HTTP."],
      ["New conversations", el("label", { className: "check" }, byDefault, "On from the start"), "Each conversation can turn it on or off for itself."],
      ["Settings list", el("label", { className: "check" }, unlisted, "Hidden"), "Leaves it out of the list under Connectors until Show hidden is ticked there. Conversations use it as before."],
      ["Headers", headerRows(link.headers, "Add a header"), "Sent by every seat, such as the server's own token."],
      ["Seats", seats, "Who may use it. Each needs a table: an agent's (claude, gpt, grok…) for all its seats, a server's (as named under Servers) for the seats that use it, or one seat's, its name in lower case without spaces (\"Claude 2\" is claude2). A seat's own comes first, then its server's, then its agent's. Headers in it are sent by those seats alone, such as a key of their own."],
      ["Tools", toolBox, "The only tools of this server a model may call."],
    ),
    el("div", { className: "pick add" }, save, test, cancel),
    failed,
  ];
}

/// Put a connector on a seat's list of those it goes without, or take it off.
function without(seat, name, off) {
  const rest = (seat.without ?? []).filter((each) => each !== name);
  seat.without = off ? [...rest, name] : rest;
}

/// The conversation's connectors: a switch for each, and under it the seats that may use it,
/// each of which can be left out.
function plugsPage() {
  const list = el("div", { className: "stack plugs" });
  for (const plug of view.connectors) {
    const box = el("input", { type: "checkbox", checked: plug.on });
    box.onchange = () => {
      const on = view.connectors.filter((each) => (each.name === plug.name ? box.checked : each.on));
      invoke("set_connectors", { on: on.map((each) => each.name) });
      showSaved();
    };
    const seats = plug.seats.map(([name, uses]) => {
      const at = cast.findIndex((seat) => seat.name === name);
      const own = el("input", { type: "checkbox", checked: uses, disabled: at < 0 || !plug.on });
      own.onchange = () => {
        without(cast[at], plug.name, !own.checked);
        castEdited = true;
        clearTimeout(settling);
        settling = setTimeout(settle, SETTLE);
      };
      const seat = view.cast.find(([each]) => each === name) ?? [name, [200, 200, 200], null];
      return el("label", { className: "check", title: `Whether ${name} may use ${plug.name} here` }, own, seatLabel(seat, plug.on));
    });
    const nobody = el("span", { className: "weak" }, "Nobody here is let in: that is set under Connectors in the app settings.");
    list.append(
      el(
        "div",
        { className: "plug" },
        el("label", { className: "check" }, box, symbol("plug"), el("strong", {}, plug.name)),
        el("div", { className: "pick who" }, ...(seats.length ? seats : [nobody])),
      ),
    );
  }
  const app = el("button", { className: "plain link" }, symbol("plug"), "Servers, tools and who is let in…");
  app.onclick = () => window.settingsOpen("connectors");
  return [
    headed("h2", "Connectors", "What the seats may use in this conversation, such as a chess board. A connector that is on is used by every seat it lets in; untick a seat to leave it out here."),
    view.connectors.length ? list : el("p", { className: "weak" }, "There are no connectors yet."),
    app,
  ];
}

/// A select of on, off, or as `whose` say (none), which is `app` now: green for on, red for off.
function onOff(now, app, whose = "Settings") {
  const tint = (value) => `var(--${value === "on" || (value === "app" && app) ? "good" : "muted"})`;
  const said = { true: "on", false: "off" }[now] ?? "app";
  const pick = el("select", {},
    ...[["app", `As in ${whose} (${app ? "on" : "off"})`], ["on", "On"], ["off", "Off"]].map(([value, label]) => {
      const option = el("option", { value, selected: value === said }, label);
      option.style.color = tint(value);
      return option;
    }));
  pick.style.color = tint(said);
  pick.addEventListener("change", () => (pick.style.color = tint(pick.value)));
  return pick;
}

/// The same, sent at once, with `more`.
function ownSay(now, app, command, whose = "Settings", more = {}) {
  const pick = onOff(now, app, whose);
  pick.onchange = () => invoke(command, { ...more, on: pick.value === "app" ? null : pick.value === "on" });
  return pick;
}

/// What running work without Run means, for the ? of each place that sets it.
const RUNS_ALONE = "Work a seat hands off starts without asking you, so its code agent changes files in the project before you have read what it is to do. One piece runs at a time in each project. After five since your last message, more of it waits for you to press Run.";

/// The folders the conversation's seats may read: each with a button to take it away, and one to
/// pick another. The app picks the folder; the page never names one.
/// What a seat may run in a project without Run: the commands you always allowed, or all of them.
function commandsOf({ name, commands, commands_auto }) {
  const all = el("input", { type: "checkbox", checked: commands_auto });
  const set = (on) => invoke("set_commands_auto", { project: name, on }).catch(toast);
  all.onchange = () => {
    if (!all.checked) return set(false);
    // Off until it is said yes to.
    all.checked = false;
    ask(`Run every command in ${name} without asking? Seats could then run anything with your rights on this computer, before you have read it. A web page, a file or a message they read could trick them into something harmful, such as deleting your files or sending them away.`, [["Run everything", () => set(true), true], ["Keep asking"]]);
  };
  const kept = commands.map((command) => {
    const no = el("button", { className: "out", title: "Ask again for this one" }, symbol("x"));
    no.onclick = () => invoke("forget_command", { project: name, command });
    return el("div", { className: "pick" }, el("code", { className: "typed" }, command), no);
  });
  return [
    el("label", { className: "check" }, all, "Run every command without asking"),
    ...(kept.length ? [el("span", { className: "weak" }, "Always allowed here:"), ...kept] : []),
  ];
}

function projectsPage() {
  const hands = pluginOn("handoff");
  const rows = el("div", { className: "stack plugs" });
  for (const project of view.projects) {
    const { name, path, coder, model, thinking, session, fork, auto } = project;
    const remove = el("button", { className: "out", title: `Stop the seats reading ${name}` }, symbol("x"), "Remove");
    remove.onclick = () => {
      // Its files in the editor are closed with it.
      const go = () => invoke("remove_project", { name });
      if (!window.work?.unsaved?.(`Removing ${name}`, go)) go();
    };
    const who = el(
      "select",
      { title: "Who does the work handed to this project" },
      ...[["claude", "Claude Code"], ["codex", "Codex"]].map(([value, label]) => el("option", { value, selected: value === coder }, label)),
    );
    who.onchange = () => invoke("set_coder", { project: name, coder: who.value });
    const tuned = el("input", { type: "text", spellcheck: false, placeholder: "Its own default", title: "The model it works with" });
    tuned.value = model;
    const levels = levelsOf(coder).map(([value, label]) => el("option", { value, selected: value === thinking }, value ? label : "Its own default"));
    const think = el("select", { title: "How long it thinks" }, ...levels);
    let chosen = model;
    const tune = () => invoke("tune_coder", { project: name, model: chosen, thinking: think.value });
    const chose = (id) => ((chosen = id), tune());
    tuned.onchange = () => chose(tuned.value);
    think.onchange = tune;
    // Its default goes by the user's own settings for it, which the list does not tell.
    const models = hands && cliModels(coder === "codex" ? "gpt" : "claude", tuned, "Its own default", false, () => chosen, chose);
    const task = el("textarea", { rows: 2, placeholder: "Work to hand to it now, such as: add a test for the parser" });
    const hand = el("button", {}, symbol("send-horizontal"), "Hand off");
    hand.onclick = () => {
      if (!task.value.trim()) return;
      invoke("hand_task", { project: name, text: task.value });
      task.value = "";
    };
    rows.append(
      el(
        "div",
        { className: "plug" },
        el("div", { className: "pick" }, symbol("folder-code"), el("strong", {}, name), remove),
        el("span", { className: "weak" }, path),
        ...(hands
          ? [
              el("div", { className: "pick" }, el("span", {}, "Work handed off goes to"), who),
              el("div", { className: "pick" }, el("span", {}, "Model"), models.box, el("span", {}, "Thinking"), think),
              models.hint,
              ...(coder === "claude" || session ? sessionPicker(name, coder, session, fork) : []),
              el("div", { className: "pick" }, el("span", {}, "Run without asking"), ownSay(auto, view.auto_run ?? draft?.handoff_auto, "set_project_auto", "this conversation", { project: name })),
              task,
              el("div", { className: "pick" }, hand),
            ]
          : []),
        ...(pluginOn("commands") ? commandsOf(project) : []),
      ),
    );
  }
  const add = el("button", {}, symbol("plus"), "Add a folder…");
  add.onclick = () => invoke("add_project");
  return [
    headed(
      "h2",
      "Projects",
      "Code the seats may read in this conversation, to talk about it. They can list, read and search its files, and cannot change them. Files git ignores, .env files and keys are never read.",
      ...(hands ? ["To change code, a seat hands the work to the project's code agent, which runs once you press Run, or by itself with Run without asking on. It works in the folder with your own settings for it: edits go through, and anything else only as those settings allow."] : []),
      ...(pluginOn("commands") ? ["Seats can ask to run a command in a project. It runs once you press Run, or by itself if you always allowed that very one here. After ten since your last message they wait for you either way."] : []),
    ),
    ...(hands ? [grid(["Run without asking", ownSay(view.auto_run, draft?.handoff_auto, "set_auto_run"), `${RUNS_ALONE} Each project can say otherwise.`])] : []),
    view.projects.length ? rows : el("p", { className: "weak" }, "No projects yet."),
    el("div", { className: "pick add" }, add),
  ];
}

/// Which session work handed to a project goes on in: a new one, that of its last hand-off, or
/// one of those Claude Code has for its folder, filled in once they are read (Codex's are not
/// listed). A tick branches off it.
function sessionPicker(name, coder, session, fork) {
  const agent = coder === "claude" ? "Claude Code" : "Codex";
  const fresh = el("option", { value: "" }, "A new session");
  const own = session ? [el("option", { value: session, selected: true }, "The session of its last hand-off")] : [];
  const pick = el("select", { title: `The ${agent} session hand-offs go on in` }, fresh, ...own);
  const branch = el("input", { type: "checkbox", checked: fork, disabled: !session });
  const tie = () => invoke("tie_session", { project: name, session: pick.value || null, fork: branch.checked && !!pick.value });
  pick.onchange = () => ((branch.disabled = !pick.value), tie());
  branch.onchange = tie;
  if (coder === "claude") invoke("project_sessions", { project: name }).then((sessions) => {
    for (const each of sessions) {
      if (each.id === session) {
        own[0].textContent = `${each.label} · ${new Date(each.changed).toLocaleString()}`;
        continue;
      }
      pick.append(el("option", { value: each.id }, `${each.label} · ${new Date(each.changed).toLocaleString()}`));
    }
  });
  return [
    el("div", { className: "pick" }, el("span", {}, "in"), pick, el("label", { className: "check", title: "Leave that session as it is and go on in a copy of it" }, branch, "Branch off it"), help("Session", `A session that is open in ${agent} at the same time gets in the way: close it there, or branch off it.`)),
  ];
}

/// How much a seat's or a code agent's model can be told to think, as a list to pick from:
/// servers take None, the CLIs more than High (`backend::effort`). An agent takes no other.
function levelsOf(agent, format = "chat") {
  const cli = ["claude", "codex", "gpt", "grok"].includes(agent);
  const more = cli || format !== "chat";
  return [
    ["", "The model's default"],
    ...(cli || format === "messages" ? [] : [["none", "None: answers at once"]]),
    ["low", "Low"],
    ["medium", "Medium"],
    ["high", "High"],
    ...(more ? [["xhigh", "Extra high"]] : []),
    ...(more && agent !== "grok" ? [["max", "Max"]] : []),
  ];
}

/// The levels for a seat: a server's go by the format it speaks.
function seatLevels(seat) {
  const table = ["claude", "gpt", "grok"].includes(seat.agent) ? null : serverOf(seat).table;
  return levelsOf(seat.agent, meta.servers?.find((server) => server.table === table)?.api);
}

/// The notes a seat of the conversation works from, in a box that starts folded when notes are
/// folded in the transcript. Drawn again in place, it stays open or folded as it was.
function notesBox(own) {
  const { name } = cast[own];
  const count = el("span", {}, "Notes");
  const list = el("div", { className: "notes" });
  const about =
    "What it wrote down for itself, and what it and the others passed to each other. The oldest fade from its memory in a long conversation; they stay in the transcript.";
  const box = el("details", { open: noted?.name === name ? noted.box.open : !draft.fold_notes }, el("summary", {}, count, help("Notes", about)), list);
  // The newest are at the end.
  box.ontoggle = () => box.open && (list.scrollTop = list.scrollHeight);
  noted = { own, name, box, count, list, key: null };
  return box;
}

/// One of them: a pencil for its own, or `from` or `to` and the other seat, in its colour with its
/// icon. Someone the conversation has no seat for, such as a group, has only a name.
function noteRow({ other, group, text }) {
  if (!other) return el("p", {}, el("span", { className: "whom", title: "Its own note" }, symbol("pencil")), text);
  const [way, name] = other;
  const seat = cast.find((each) => each.name === name);
  const who = el("span", { className: "named" }, seat ? symbol(iconOf(seat)) : "", name);
  if (seat) who.style.color = rgb(seat.colour);
  return el("p", {}, el("span", { className: "whom" }, way, who, group ? `to ${group}` : ""), text);
}

/// Fill the notes box on show, when a note was written or taken back since it last was.
async function fillNotes(view) {
  const it = noted;
  if (!it) return;
  const key = JSON.stringify((view.lines ?? []).filter((line) => line.kind === "aside").map((line) => [line.name, line.text]));
  if (key === it.key) return;
  it.key = key;
  const notes = await invoke("notes_here", { seat: it.own }).catch((e) => String(e));
  if (it !== noted || it.key !== key) return; // left, or asked again since
  const { list } = it;
  const atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 8;
  if (typeof notes === "string") return list.replaceChildren(el("p", { className: "bad" }, notes));
  it.count.textContent = notes.length ? `Notes (${notes.length})` : "Notes";
  const none = el("p", { className: "weak" }, "No notes yet.");
  list.replaceChildren(...(notes.length ? notes.map(noteRow) : [none]));
  if (atEnd) list.scrollTop = list.scrollHeight;
}

/// What each block of a prompt is there for: what that is called, its colour, and the page it is set
/// on, in the app's settings and in a conversation's. `app` is told whatever is set.
const SOURCES = {
  app: ["The app", "--weak", "prompt", "prompt"],
  character: ["Character mode", "--syn-keyword", "prompt", "brief"],
  actions: ["Actions", "--syn-invalid", "prompt", "brief"],
  goes_on: ["Go on until tagged", "--syn-function", "turns", "flow"],
  groups: ["Groups", "--syn-number", "prompt", "seat"],
  whispers: ["Whispers", "--syn-property", "turns", "flow"],
  open_notes: ["Open notes", "--syn-string", "turns", "flow"],
  tools: ["Tools", "--syn-type", "connectors", "connectors"],
  projects: ["Projects", "--git-added", "prompt", "projects"],
  handoff: ["Code hand-off", "--git-changed", "plugin-handoff", "app:plugin-handoff"],
  past: ["Previous conversations", "--voice", "turns", "brief"],
  files: ["Files", "--syn-string", "seat", "seat"],
  images: ["Images", "--syn-type", "plugin-images", "app:plugin-images"],
  memories: ["Memories", "--syn-function", "memories", "app:memories"],
  web: ["Web", "--syn-property", "plugin-web", "app:plugin-web"],
  board: ["Board", "--git-added", "plugin-board", "app:plugin-board"],
  commands: ["Commands", "--git-added", "plugin-commands", "app:plugin-commands"],
  reminders: ["Reminders", "--warn", "plugin-reminders", "app:plugin-reminders"],
  dice: ["Dice & calculator", "--syn-number", "plugin-dice", "app:plugin-dice"],
  reactions: ["Reactions", "--syn-keyword", "seat", "seat"],
  about: ["About you", "--good", "you", "app:you"],
  brief: ["This conversation's instructions", "--accent", "prompt", "brief"],
  general: ["Your instructions for all", "--warn", "prompt", "app:prompt"],
  own: ["Its own instructions", "--bad", "seat", "seat"],
};
/// Whose wording a block has, where it is not the app's.
const WORDED = { settings: "Your wording", conversation: "This conversation's wording", full: "The app's wording: your own are too long together" };

/// Go to the page a source is set on. On the seat's own page there is nowhere to go.
function toSource(source) {
  const [, , app, here] = SOURCES[source];
  const to = scope === "app" ? app : here;
  if (to === "seat") return $("page").querySelector(source === "own" ? ".instructions textarea" : ".grid")?.scrollIntoView({ block: "center" });
  if (to.startsWith("app:")) return window.settingsOpen(to.slice(4));
  page = to;
  show();
}

/// Open the Prompt page on one block.
function toWording(key) {
  wordingOpen = key;
  page = "prompt";
  show();
}

/// What a seat is told, block by block, each marked with what it is there for. Pointing at one of the
/// names above marks its blocks.
function toldBlocks(blocks) {
  const plain = blocks.filter((block) => block.text).map((block, i) => (i ? block.gap : "") + block.text).join("");
  const list = el("div", { className: "told" });
  for (const { key, source, text, from } of blocks) {
    const [label, colour] = SOURCES[source];
    const wording = meta.wordings.find((each) => each.key === key);
    const name = el("button", { className: "plain link", title: "Go to where this is set" }, label);
    name.onclick = () => toSource(source);
    const change = el("button", { className: "plain link", title: "Change what the seats are told here" }, wording?.title ?? "", symbol("pencil"));
    change.onclick = () => toWording(key);
    const row = el(
      "div",
      { className: "told-block" },
      el("div", { className: "told-head" }, name, ...(WORDED[from] ? [el("span", { className: "tag fixed" }, WORDED[from])] : []), ...(wording ? [change] : [])),
      text ? el("div", {}, text) : el("div", { className: "weak" }, "Left out: your wording is empty."),
    );
    row.dataset.source = source;
    row.style.setProperty("--source", `var(${colour})`);
    list.append(row);
  }
  const mark = (source) => {
    list.classList.toggle("marking", !!source);
    for (const row of list.children) row.classList.toggle("marked", row.dataset.source === source);
    // The first of them is in sight.
    const first = [...list.children].find((row) => row.dataset.source === source);
    if (first) list.scrollTop = first.offsetTop - list.offsetTop;
  };
  const legend = [...new Set(blocks.map((block) => block.source))].map((source) => {
    const [label, colour] = SOURCES[source];
    const button = el("button", { className: "plain source", title: "Go to where this is set" }, label);
    button.style.setProperty("--source", `var(${colour})`);
    button.onclick = () => toSource(source);
    button.onpointerenter = button.onfocus = () => mark(source);
    button.onpointerleave = button.onblur = () => mark(null);
    return button;
  });
  const copy = el("button", {}, symbol("clipboard-copy"), "Copy");
  copy.onclick = () => navigator.clipboard.writeText(plain).catch((e) => console.error("Not copied:", e));
  return [el("div", { className: "sources" }, ...legend), list, el("div", { className: "pick" }, copy, el("small", { className: "weak" }, `${plain.length.toLocaleString()} characters`))];
}

/// The words that are filled in in a wording, and with what.
const FILLED =
  "Filled in as it is sent: {me} the seat, {human} you, {back} your tag, {readers} who sees a seat's notes, {others} the other seats, {count} how many there are, {one} assistant or character, {tags} and {names} the others' tags with and without @, {groups} and {circles} the groups with and without @, {language}, {servers} and {projects} what it may use, {search} and {read} the tools for previous conversations, {memories} the pinned memories, {recall} the tool that searches the rest, {fetch} and {look} the tools that open a web page and search the web.";

/// The blocks the app words, each with the app's text and one's own. In the app's settings they are
/// for every conversation; in a conversation's, for that one.
function promptPage() {
  const mine = scope === "conversation";
  const open = wordingOpen;
  wordingOpen = null;
  const about = mine
    ? "How the app tells the seats of this conversation what to do. A block is worded as in the app settings until you choose otherwise. Counts from the next reply."
    : "How the app tells every seat what to do, block by block. A seat is told only the blocks that apply; its page shows which. A conversation can have wordings of its own. Counts from the next reply.";
  const out = [headed("h2", "Prompt", about, FILLED)];
  if (!mine) {
    out.push(
      el("h3", {}, "For every seat"),
      grid(
        [
          "Reply language",
          text(...bind(draft, "reply_language"), "Same as yours"),
          `Empty: the language you write or speak.${pluginSet("voice") ? " The Kokoro voices only speak English well." : ""}`,
        ],
        [
          "Instructions",
          instructions("group", ...bind(draft, "instructions"), "Such as: keep it brief, or who you are"),
          `Added to what every model is told. ${FILLED_HERE}`,
        ],
      ),
    );
  }
  let last = "";
  for (const text of meta.wordings) {
    if (text.title !== last) out.push(el("h3", {}, (last = text.title)));
    out.push(wordingBox(text, mine, open === text.key));
  }
  if (open) setTimeout(() => $("page").querySelector(".wording[data-open]")?.scrollIntoView({ block: "center" }));
  return out;
}

/// Send the conversation's wording that was typed, if it is not saved yet: when its box is left, and
/// when the page or the settings are, which need not take the focus from it first.
function saveWording() {
  const send = wordingTyped;
  wordingTyped = null;
  send?.();
}

/// One block on the Prompt page: when it is told, the app's text, and a box for one's own.
function wordingBox({ key, when, app, needs }, mine, open) {
  const settings = () => draft.prompt[key];
  const state = el("span", { className: "tag fixed" });
  const box = el("textarea", { rows: 4, maxLength: meta.max_wording, spellcheck: false });
  const count = el("small", { className: "weak" });
  const warning = el("small", { className: "bad" });
  const original = el("pre", {}, app);
  const reset = el("button", {}, symbol("lucide/rotate-ccw"), "The app's text");
  const pick = el("select", {}, ...[["settings", "As in Settings"], ["app", "The app's"], ["own", "Its own"]].map(([value, label]) => el("option", { value }, label)));
  const whose = () => (!mine ? (settings() === undefined ? "app" : "own") : !(key in wordings) ? "settings" : wordings[key] === null ? "app" : "own");
  const now = () => (mine && typeof wordings[key] === "string" ? wordings[key] : mine && wordings[key] === null ? app : settings() ?? app);
  const redraw = () => {
    const at = whose();
    pick.value = at;
    state.textContent = { own: mine ? "Its own" : "Your wording", app: mine ? "The app's" : "", settings: settings() === undefined ? "" : "Your wording" }[at];
    state.hidden = !state.textContent;
    box.hidden = mine && at !== "own";
    reset.disabled = at !== "own";
    reset.hidden = box.hidden;
    // What is in force, where there is no box to show it.
    original.textContent = box.hidden ? now() || "Left out." : app;
    original.hidden = !box.hidden && at !== "own";
    const text = box.hidden ? now() : box.value;
    count.textContent = box.hidden ? "" : `${text.length} of ${meta.max_wording}`;
    warning.textContent = !text.trim()
      ? needs
        ? "Left out: seats are not told of this, and may get it wrong."
        : "Left out."
      : needs && !text.includes(needs)
        ? `The app reads replies by this: without ${needs} in it, seats may get it wrong.`
        : "";
  };
  const send = () => invoke("set_wording", { key, whose: whose(), text: wordings[key] ?? "" }).then(showSaved, (e) => showUnsaved(String(e)));
  box.value = now();
  box.oninput = () => {
    if (mine) wordingTyped = send;
    if (mine) wordings[key] = box.value;
    else {
      if (box.value === app) delete draft.prompt[key];
      else draft.prompt[key] = box.value;
      edited();
    }
    redraw();
  };
  // A conversation's is saved when the box is left, as its instructions are.
  box.onblur = saveWording;
  pick.onchange = () => {
    if (pick.value === "settings") delete wordings[key];
    else wordings[key] = pick.value === "app" ? null : settings() ?? app;
    box.value = now();
    window.undo?.start(box);
    redraw();
    send();
  };
  reset.onclick = () => {
    if (mine) wordings[key] = app;
    else delete draft.prompt[key];
    window.undo?.keep(box);
    box.value = app;
    redraw();
    if (mine) send();
    else edited();
  };
  redraw();
  const details = el(
    "details",
    { className: "wording", open },
    el("summary", {}, when, " ", state),
    el("div", { className: "stack" }, ...(mine ? [pick] : []), box, warning, el("div", { className: "pick" }, reset, count), original),
  );
  if (open) details.dataset.open = "";
  return details;
}

/// One seat's page: whether it takes part, its name, agent, voice, speed, model, colour and
/// instructions. `own` is the place of one of the conversation's own seats instead: it has
/// no switch and is not removed here, and its name stays once it has spoken or been spoken to.
function seatPage(i, own = -1) {
  const mine = own >= 0;
  const key = mine ? castKey(own) : seatKey(i);
  const seat = mine ? cast[own] : draft.seat[i];
  const fixed = mine && meta.fixed.includes(seat.name);
  const heading = el("span", {}, seat.name);
  if (seat.enabled || mine) heading.style.color = rgb(seat.colour);

  const summary = el("span", {}, `What ${seat.name} is told`);
  const name = el("input", { id: "seat-name", type: "text", maxLength: meta.max_name, spellcheck: false });
  name.value = seat.name;
  // Also called with false, to show a name that was changed when it was applied.
  name.oninput = (typed) => {
    seat.name = name.value;
    heading.textContent = seat.name;
    summary.textContent = `What ${seat.name} is told`;
    if (typed) edited();
  };
  name.onblur = () => (name.value = seat.name);
  name.disabled = fixed;
  // In a conversation, a button beside it picks a name that no other seat there has.
  let named = name;
  if (mine && !fixed) {
    const random = el("button", { title: "Pick a name at random" }, symbol("dices"));
    random.onclick = () => {
      window.undo?.keep(name);
      name.value = randomName(seat.voice, cast.filter((other) => other !== seat).map((other) => other.name));
      name.oninput(true);
    };
    named = el("div", { className: "pick" }, name, random);
  }

  // One list of where its replies come from: a CLI, or a server of providers.toml, whose
  // models the Model box then lists.
  const api = ["gemini", "deepseek", "ollama", "custom"].includes(seat.agent);
  const found = api ? serverOf(seat) : {};
  const sources = sourcesOf(found);
  const agents = el("select");
  const group = (label, list) =>
    list.length &&
    agents.append(el("optgroup", { label }, ...list.map(([at, each]) => el("option", { value: at, selected: each.now(seat, found) }, each.label))));
  const indexed = sources.map((each, at) => [at, each]);
  group("Command line", indexed.filter(([, each]) => !each.server));
  group("Servers", indexed.filter(([, each]) => each.server));
  agents.onchange = () => {
    const picked = sources[Number(agents.value)];
    if (!picked.agent) return; // the missing server it already has
    // The logo goes with the server, unless another was picked for the seat.
    const logo = (table) => makerIcon(meta.servers.find((server) => server.table === table));
    if ((seat.icon ?? "") === logo(found.table)) seat.icon = logo(picked.provider);
    seat.agent = picked.agent;
    if (picked.provider) seat.provider = picked.provider;
    else delete seat.provider;
    if (!seatLevels(seat).some(([level]) => level === (seat.thinking ?? ""))) seat.thinking = "";
    edited();
    show();
  };
  const link = el("button", { className: "plain link" }, "Servers…");
  link.onclick = () => window.settingsOpen("servers");
  const where = el("div", { className: "hint" });
  if (found.local) where.replaceChildren(el("span", { className: "weak" }, "Ollama on this computer. Add a server under "), link);
  else if (found.missing) where.replaceChildren(el("span", { className: "bad" }, `No [${found.missing}] in providers.toml: pick a server, or add one under `), link);
  else where.replaceChildren(link);

  const remove = el("button", { className: "remove danger" }, symbol("trash"), "Remove from the table");
  remove.onclick = () =>
    askRemove(dropAgent(seat), () => {
      invoke("hush");
      draft.seat.splice(i, 1);
      edited();
      up("agents");
    });

  const voices = el("select");
  const all = new Set([...meta.voices, seat.voice]);
  const best = BEST_VOICES.filter((voice) => all.has(voice));
  const rest = [...all].filter((voice) => !best.includes(voice));
  for (const [label, group] of [["Recommended", best], ["Others", rest]]) {
    if (!group.length) continue;
    const options = group.map((voice) => {
      const option = el("option", { value: voice, selected: voice === seat.voice }, voiceLabel(voice));
      option.style.color = voiceColour(voice);
      return option;
    });
    voices.append(el("optgroup", { label }, ...options));
  }
  voices.style.color = voiceColour(seat.voice);
  voices.onchange = () => ((seat.voice = voices.value), (voices.style.color = voiceColour(seat.voice)), edited());
  const play = el("button", { id: "preview" }, symbol("play"));
  play.onclick = () =>
    view.previewing === key ? invoke("hush") : invoke("preview", { key, voice: seat });

  const glyph = iconPick(seat);
  glyph.style.setProperty("--seat", rgb(seat.colour));
  const picked = colourPick(
    () => seat.colour,
    (v) => ((seat.colour = v), (heading.style.color = rgb(v)), glyph.style.setProperty("--seat", rgb(v))),
  );

  // The connectors that let this seat of the conversation in: each can be left out. One that is
  // off here is shown unticked and cannot be ticked; what was chosen for it is kept for when it is on.
  const open = mine ? view.connectors.filter((plug) => plug.seats.some(([name]) => name === seat.name)) : [];
  const plugs = open.map((plug) => {
    const box = el("input", { type: "checkbox", checked: plug.on && !(seat.without ?? []).includes(plug.name), disabled: !plug.on });
    box.onchange = () => (without(seat, plug.name, !box.checked), edited());
    const off = plug.on ? [] : [el("span", { className: "weak" }, "· off in this conversation")];
    const title = plug.on ? "" : `${plug.name} is off in this conversation. Turn it on under Connectors.`;
    return el("label", { className: "check", title }, box, plug.name, ...off);
  });

  // What its model can do, where the server says: a line under Model, and no Thinking to set
  // for a model that has none.
  const thinking = choice(() => seat.thinking ?? "", (v) => (seat.thinking = v), seatLevels(seat));
  const can = el("div", { className: "hint weak" });
  const tell = () => {
    const model = seat.model;
    abilitiesOf(seat).then((it) => {
      if (seat.model !== model) return;
      const context = it?.context ? [`context ${it.context.toLocaleString()}`] : [];
      const said = it
        ? [it.thinks ? "Thinks" : "Does not think", it.sees && "sees images", it.tools && "takes tools", ...context]
        : [];
      can.textContent = said.filter(Boolean).join(" · ");
      thinking.disabled = !!it && !it.thinks;
      if (!it) return;
      thinking.title = it.thinks ? "Many local models only take on or off." : "This model does not think.";
    });
  };
  // What its model takes: the user's own number only counts where nothing says it.
  const most = el("input", { type: "number", min: 1, step: 1, placeholder: "Not set" });
  most.value = seat.context ?? "";
  most.oninput = () => {
    const tokens = Number(most.value);
    seat.context = Number.isSafeInteger(tokens) && tokens > 0 ? tokens : null;
    edited();
  };
  const reported = el("div", { className: "hint weak" });
  const measure = () => {
    const model = seat.model;
    reported.textContent = "";
    capacityOf(seat).then((tokens) => {
      if (seat.model !== model) return;
      reported.textContent = tokens ? `Reported: ${tokens.toLocaleString()} tokens. That is what is used.` : "Not reported so far.";
    });
  };
  measure();
  const models = modelPick(seat, api, () => (tell(), measure()));
  if (api && models.classList.contains("stack")) (models.append(can), tell());

  // In sections, each its own grid: who it is comes first, right under its name.
  const rows = [
    grid(
      [
        "Name",
        named,
        fixed
          ? "It has spoken or been spoken to in this conversation, so its name stays."
          : "What you and the other models call it. Letters, digits and spaces; no two seats share one.",
      ],
      ["Colour", picked, "Its name, and its tag in a message."],
      ["Icon", glyph, "Before its name. Default is its agent's logo."],
      ...(mine
        ? [[
            "Groups",
            text(() => (seat.groups ?? []).join(", "), (v) => (seat.groups = tagsOf(v)), "Guards"),
            "Seats with the same group can be spoken to at once: @guards is everyone in Guards. Comma between groups.",
          ]]
        : [[
            "Tags",
            tagsBox(text(() => (seat.tags ?? []).join(", "), (v) => (seat.tags = tagsOf(v)), "fast, local"), seat, [serverTag(seat)]),
            "Comma between tags. The Agents list and Add a seat group by them. The server's is added by itself.",
          ]]),
    ),
    el("h3", {}, "Model"),
    grid(
      ["Agent", el("div", { className: "stack" }, agents, where), "Where its replies come from: a CLI, or a server in providers.toml. Servers are added under Servers."],
      ["Model", models],
      [
        "Thinking",
        thinking,
        api
          ? "How long it thinks before it answers. Less is quicker; not every server or model takes it."
          : "How long it thinks before it answers. Less is quicker; not every model takes every level.",
      ],
      [
        "Context size",
        el("div", { className: "stack" }, most, reported),
        "The most tokens its model takes, to show how full it is. Your own number is used only where its CLI or server does not say. Claude says it with its first reply. Shown in a conversation with Token usage on.",
      ],
    ),
    ...(pluginSet("voice")
      ? [
          el("h3", {}, "Voice"),
          grid(
            ["Voice", el("div", { className: "pick" }, voices, play)],
            ["Speed", slider(...bind(seat, "speed"), { min: 0.7, max: 1.5, step: 0.05, show: (v) => `${v.toFixed(2)}×` })],
          ),
        ]
      : []),
    el("h3", {}, "What it may do"),
    grid(
      ...(plugs.length ? [["Connectors", el("div", { className: "pick who" }, ...plugs), "What it may use in this conversation. Unticked, it goes without."]] : []),
      [
        "Files",
        check(() => !!seat.files, (v) => (seat.files = v), "May hand you files"),
        "Code, notes, tables, drawings as SVG, shown in the transcript. Leave it off for small models: what it writes costs them context.",
      ],
      [
        "Reactions",
        check(() => !!seat.reacts, (v) => (seat.reacts = v), "May react to messages"),
        "Now and then it puts an emoji on a message, beside what it says. It sees yours either way. Leave it off for small models: it is one more thing to keep in mind.",
      ],
      [
        "Fair rotation",
        check(() => !!seat.exempt, (v) => (seat.exempt = v), "Outside the rotation"),
        "For a judge or moderator: it can always be tagged, and nobody waits for it.",
      ],
    ),
    el("h3", {}, "Instructions"),
    grid(
      [
        "Instructions",
        instructions("personality", ...bind(seat, "instructions"), "Such as: play the sceptic, or be the funny one"),
        `For this seat alone, after the ones for every seat, under Prompt. ${FILLED_HERE}`,
      ],
    ),
  ];
  // What the model is told is asked for when the box is opened: it follows the draft.
  const told = el("div");
  const about = mine
    ? "With who is in this conversation now, and its instructions at the end."
    : "As if every agent offered under Add a seat were in the call, with your instructions at the end.";
  const box = el(
    "details",
    {},
    el("summary", {}, summary, help("What it is told", `${about} Naming one model changes the sentence about tags. Each part says what it is there for; click that to go there, or the pencil to change the words.`)),
    told,
  );
  box.ontoggle = async () => {
    if (!box.open) return;
    const asked = mine ? invoke("told_here", { seat: own, draft: seat }) : invoke("told", { seat: i, config: draft });
    told.replaceChildren(...(await asked.then(toldBlocks, (e) => [el("p", { className: "bad" }, String(e))])));
  };
  // What goes with it each time, which only a conversation has.
  const parts = el("div", { className: "told" });
  const sent = el(
    "details",
    {},
    el("summary", {}, "Sent with each reply", help("Sent with each reply", "What comes after that, as things stand now: the conversation so far, its notes and private messages, and what it is to answer. A server that takes messages in turns is sent the same in turns.")),
    parts,
  );
  sent.ontoggle = async () => {
    if (!sent.open) return;
    const part = ([title, text]) => el("div", { className: "told-block" }, el("div", { className: "told-head" }, el("span", {}, title)), el("div", {}, text || "Nothing yet."));
    parts.replaceChildren(...(await invoke("sent_here", { seat: own }).then((all) => all.map(part), (e) => [el("p", { className: "bad" }, String(e))])));
  };

  if (mine) {
    const note = "Only in this conversation. What a new seat starts as is set under Agents.";
    const people = backTo("People", () => up("people"));
    // Taking a seat out leaves a line and keeps it under People, where it can be brought back.
    const present = view.cast.some(([who]) => who === seat.name);
    const out = present
      ? el("button", { className: "remove danger" }, symbol("trash"), "Take out of this conversation")
      : el("button", { className: "remove", disabled: view.full }, symbol("plus"), "Bring back");
    out.onclick = () => {
      const name = seat.name;
      if (!present) return invoke("join_conversation", { name });
      if (view.holder !== name) invoke("leave_conversation", { name });
      else window.interrupting(`Taking ${name} out`, () => invoke("leave_conversation", { name }));
      up("people");
    };
    return [people, el("h2", {}, heading, help(seat.name, note)), ...rows, box, sent, notesBox(own), out];
  }

  const back = backTo("Agents", () => up("agents"));

  return [
    back,
    el(
      "h2",
      {},
      check(...bind(seat, "enabled"), heading),
      state(seat.enabled, "Hidden"),
    ),
    ...rows,
    box,
    remove,
  ];
}

/// What a copy of a preset or snippet called `name` is called: "Debate (copy)", then "Debate (copy 2)",
/// also when it is a copy that is copied. As `scenario::copy_title` has it for scenarios.
function copyName(name, taken) {
  const base = name.replace(/ \(copy( \d+)?\)$/, "");
  const used = new Set(taken.map((each) => each.trim().toLowerCase()));
  for (let n = 1; ; n++) {
    const tried = `${base} (copy${n === 1 ? "" : ` ${n}`})`;
    if (!used.has(tried.toLowerCase())) return tried;
  }
}

/// A button that copies a preset or snippet and opens the copy, with its name ready to be typed over.
/// A copy comes last, as a new one does.
function duplicating(kind, item, ...label) {
  const button = el("button", { title: `A copy of ${keptName(item)} to change` }, symbol("lucide/copy"), ...label);
  button.onclick = () => {
    const items = draft[kind];
    items.push({ ...structuredClone(item), name: copyName(keptName(item), items.map(keptName)) });
    openNew(kind);
  };
  return button;
}

/// Open the page of the preset or snippet just added, its name picked to be typed over.
function openNew(kind) {
  page = keptKey(kind, draft[kind].length - 1);
  edited();
  show();
  $("page").querySelector("input")?.select();
}

/// The presets or the snippets, each opening its own page.
function keptList(kind) {
  const { list: key, title } = KEPT[kind];
  const items = draft[kind];
  const typed = kind === "preset";
  const tags = tagRow(kind, items, show, arrangeMenus(kind, items, show, typed ? [["kind", "Type"]] : []));
  const list = el("div", { className: "grid presets" });
  const row = ({ item, i }) => {
    const open = el("button", { className: "plain", ariaLabel: `Edit ${keptName(item)}` }, keptName(item));
    peek(open, item.text);
    if (typed && presetKind(item) !== "any") open.append(el("small", { className: "kind weak" }, PRESET_KINDS.find(([key]) => key === presetKind(item))[1]));
    if (item.tags?.length) open.append(tagBadges(item.tags));
    open.onclick = () => ((page = keptKey(kind, i)), show());
    const drop = confirming(`Remove the ${kind} ${keptName(item)}`, () => dropKept(kind, item), () => {
      items.splice(i, 1);
      edited();
      show();
    });
    list.append(open, duplicating(kind, item), drop);
  };
  // Each with its place in the settings, which its page and its removal go by.
  const shown = items.map((item, i) => ({ item, i, tags: item.tags, kind: item.kind })).filter(({ item }) => shownFor(kind, item));
  for (const [heading, group] of laidOut(kind, shown, ({ item }) => keptName(item))) {
    list.append(...groupHeading(heading, group, arrangement(kind).group === "tag"));
    group.forEach(row);
  }
  const add = el("button", {}, symbol("plus"), `Add a ${kind}`);
  add.onclick = () => {
    items.push({ name: `New ${kind}`, text: "" });
    openNew(kind);
  };
  return [
    listHead(title, KEPT[kind].about, add),
    tags,
    items.length ? list : el("p", { className: "weak" }, `No ${key}.`),
  ];
}

/// One preset or snippet: its name and its text, opened from its list.
function keptPage(kind, i) {
  const { list, title, field, placeholder, hint } = KEPT[kind];
  const item = draft[kind][i];
  const heading = el("span", {}, keptName(item));
  const name = text(() => item.name, (v) => ((item.name = v), (heading.textContent = keptName(item))), "Name");
  const words = area(...bind(item, "text"), placeholder);
  words.rows = 10;
  const tags = tagsBox(text(() => (item.tags ?? []).join(", "), (v) => (item.tags = tagsOf(v)), "games, debug"), item);
  const type = kind === "preset" ? [["Type", choice(() => presetKind(item), (v) => (item.kind = v), PRESET_KINDS), "Where it is offered: Group for a conversation's instructions and those every model gets, Personality for an agent's own, Any for both."]] : [];
  const back = backTo(title, () => up(list));
  const remove = el("button", { className: "danger" }, symbol("trash"), `Remove ${kind}`);
  remove.onclick = () =>
    askRemove(dropKept(kind, item), () => {
      draft[kind].splice(i, 1);
      edited();
      up(list);
    });
  return [back, el("h2", {}, heading), grid(["Name", name], ...type, [field, words, hint], ["Tags", tags, "Comma between tags. Pickers group by them."]), el("div", { className: "buttons ender" }, duplicating(kind, item, "Duplicate"), remove)];
}

// Scenarios: the app's own, kept as folders of Markdown and saved through their own commands,
// not with the settings. A page names one by its id: "scenario-The-Lighthouse".

let scenes = null; // the list, as the app last gave it; null to ask again
let scene = null; // the one whose page is open: { id, data, error, timer }
let sceneNote = ""; // what the last action on the list said
const sceneKey = (id) => `scenario-${id}`;
const sceneOf = (key) => (key.startsWith("scenario-") ? key.slice(9) : null);

/// Save the open scenario now if a change is waiting, and wait for a save under way.
function flushScene() {
  if (!scene?.timer) return scene?.saving ?? Promise.resolve();
  clearTimeout(scene.timer);
  scene.timer = null;
  return saveScene();
}

/// Its page is left: it is saved, and removed if nothing was filled in.
async function leaveScene() {
  const left = scene;
  const saved = flushScene();
  scene = null;
  await saved;
  // What was typed is not in the files.
  if (left.failed) return;
  const gone = await invoke("scenario_left", { id: left.id }).catch(() => false);
  if (!gone) return;
  scenes = null;
  forget(sceneKey(left.id));
  if (!draft) return;
  if (page === "scenarios") show();
  else backButton();
}

function saveScene() {
  return (scene.saving = storeScene(scene));
}

async function storeScene(open) {
  const { id, data } = open;
  try {
    // Here a character is [name, text, agent, gender, groups, real name], so those move with it; the app keeps them apart.
    const characters = data.characters.map(([name, text]) => [name, text]);
    const players = data.characters.map(([, , agent]) => agent ?? "");
    const genders = data.characters.map(([, , , gender]) => gender ?? "");
    const groups = data.characters.map(([, , , , groups]) => groups ?? []);
    const real = data.characters.map(([, , , , , real]) => real ?? "");
    await invoke("scenario_save", { id, scenario: { ...data, characters, players, genders, groups, real } });
    open.failed = false;
    scenes = null;
    sceneState("");
    showSaved();
  } catch (e) {
    open.failed = true;
    sceneState(`Not saved: ${e}`);
  }
}

/// A line under the scenario's page, said without drawing the page again.
function sceneState(line) {
  const out = $("scene-state");
  if (out) out.textContent = line;
}

/// A scenario's characters or its modifiers, each a name and its text, to edit, reorder and
/// remove, with the button that adds one. `beside` makes a list of what stands beside the name. `place` is which `.scene-list` of the page it is.
function sceneList(items, place, { what, called, name: [max, tip], words: [about, rows], least = 0, most = Infinity, beside = null }) {
  const list = el("div", { className: "scene-list" });
  const changed = () => (sceneEdited(), show());
  const moving = [];
  items.forEach((item, i) => {
    const grip = el("span", { className: "grip" }, items.length > 1 ? symbol("grip-vertical") : "");
    const name = sceneText(...bind(item, 0), "Name", max);
    name.title = tip;
    const drop = confirming(`Remove this ${what}`, () => `Remove ${item[0] || `this ${what}`}?`, () => (items.splice(i, 1), changed()));
    drop.disabled = items.length <= least;
    const row = el("div", { className: "scene-item" }, el("div", { className: "scene-head" }, grip, name, ...(beside?.(item) ?? []), drop), sceneArea(...bind(item, 1), about, rows));
    list.append(row);
    if (items.length > 1) moving.push([row, item[0], grip]);
  });
  sortable(moving, (from, to) => (items.splice(to, 0, ...items.splice(from, 1)), changed()), "Drag to change the order");
  const add = el("button", { disabled: items.length >= most }, symbol("plus"), `Add a ${what}`);
  add.onclick = () => {
    items.push([`${called} ${items.length + 1}`, ""]);
    changed();
    [...$("page").querySelectorAll(".scene-list")][place]?.lastElementChild?.querySelector("input")?.select();
  };
  return [list, add];
}

function sceneEdited() {
  clearTimeout(scene.timer);
  const open = scene;
  scene.timer = setTimeout(() => {
    open.timer = null;
    if (scene === open) saveScene();
  }, SETTLE);
}

function sceneText(get, set, placeholder = "", max = 0) {
  const input = el("input", { type: "text", placeholder, spellcheck: false });
  if (max) input.maxLength = max;
  input.value = get();
  input.oninput = () => (set(input.value), sceneEdited());
  return input;
}

function sceneArea(get, set, placeholder, rows = 3) {
  const input = el("textarea", { rows, placeholder });
  input.value = get();
  input.oninput = () => (set(input.value), sceneEdited());
  return input;
}

/// The agent a character is offered with when its scenario starts, kept third in `item`.
function playedBy(item) {
  const offered = view?.templates ?? [];
  const options = [["", "Any agent"], ...offered.map(([name, colour, face]) => [name, name, face, colour])];
  // One since removed or turned off is still shown: it may come back.
  if (item[2] && !offered.some(([name]) => name === item[2])) options.push([item[2], `${item[2]} (not there)`]);
  return picker(options, item[2] ?? "", `Who plays ${item[0] || "this character"} unless you pick another`, (to) => ((item[2] = to), sceneEdited())).button;
}

/// Whether a character is a woman or a man unless changed when its scenario starts, kept fourth in `item`.
function genderOf(item) {
  const { button } = picker(GENDERS, item[3] ?? "", `Whether ${item[0] || "this character"} is a woman or a man unless you pick another`, (to) => ((item[3] = to), sceneEdited()));
  button.classList.add("gender");
  return button;
}

/// The groups a character is in, kept fifth in `item`.
function groupsOf(item) {
  const input = sceneText(() => (item[4] ?? []).join(", "), (v) => (item[4] = tagsOf(v)), "Groups");
  input.classList.add("groups");
  input.ariaLabel = `Groups of ${item[0] || "this character"}`;
  input.title = "Such as Guards, or Guards, Staff: @guards is then everyone in it";
  return input;
}

/// A character's real name, when the others know it by another, kept sixth in `item`.
function realOf(item) {
  const input = sceneText(() => item[5] ?? "", (v) => (item[5] = v), "Real name", 24);
  input.classList.add("real");
  input.ariaLabel = `Real name of ${item[0] || "this character"}`;
  input.title = "For one the others know by a number or another name";
  return input;
}

/// Open a scenario's page after the list changed under it.
function toScene(id) {
  scenes = null;
  if (scene) leaveScene();
  sceneNote = "";
  page = sceneKey(id);
  show();
}

/// Start a scenario: settings close and the window asks who plays whom.
async function startScene(id) {
  await flushScene();
  // It is to be read again as it starts, so it stays even with nothing filled in.
  scene = null;
  settingsClose();
  window.scenarioStart(id);
}

function scenariosPage() {
  if (scenes === null) {
    invoke("scenarios").then((list) => {
      scenes = list;
      listedScenes = list;
      if (page === "scenarios" && draft) show();
    });
  }
  // Not while the list is asked for, which would let go of the tags picked.
  const narrowing = scenes === null ? "" : tagRow("scenario", scenes, show);
  const list = el("div", { className: "grid scenes" });
  const made = (doing) => async () => {
    try {
      const id = await doing();
      if (id) toScene(id);
    } catch (e) {
      sceneNote = `${e}`;
      show();
    }
  };
  const row = (listed) => {
    const { id, title, summary, characters, tags = [] } = listed;
    const open = el("button", { className: "plain", title: summary ? `${summary}\n\nEdit ${title}` : `Edit ${title}` }, title);
    if (tags.length) open.append(tagBadges(tags));
    open.onclick = () => toScene(id);
    const count = el("span", { className: "weak" }, characters === 1 ? "1 character" : `${characters} characters`);
    const start = el("button", { title: `Start a conversation from ${title}` }, symbol("play"), "Start");
    start.onclick = () => startScene(id);
    const drop = confirming(`Move ${title} to the ${BIN}`, () => `Move “${title}” to the ${BIN}?`, async () => {
      sceneNote = await invoke("scenario_delete", { id }).then(() => `${title} is in the ${BIN}.`, (e) => `Not removed: ${e}`);
      scenes = null;
      forget(sceneKey(id));
      show();
    });
    const copy = el("button", { title: `A copy of ${title} to change` }, symbol("lucide/copy"));
    copy.onclick = made(() => invoke("scenario_copy", { id }));
    list.append(open, count, start, copy, drop);
  };
  const shown = (scenes ?? []).filter((listed) => shownFor("scenario", listed));
  for (const [heading, group] of laidOut("scenario", shown, (listed) => listed.title)) {
    list.append(...groupHeading(heading, group));
    group.forEach(row);
  }
  const add = el("button", {}, symbol("plus"), "New scenario");
  add.onclick = made(() => invoke("scenario_new", { title: "New scenario" }));
  const take = el("button", { title: "Copy a scenario's folder in: Personalities, System.md, Modifiers, Opening.md" }, symbol("lucide/folder-open"), "Import a folder…");
  take.onclick = made(() => invoke("scenario_import"));
  return [
    listHead(
      "Scenarios",
      "Characters, the rules they share, modifiers to add to those and an opening. Start one with the masks button beside New conversation, or here. Each is a folder in scenarios, beside the conversations.",
      add,
      take,
    ),
    sceneNote ? el("p", { className: "weak" }, sceneNote) : "",
    narrowing,
    scenes === null ? el("p", { className: "weak" }, "Looking…") : scenes.length ? list : el("p", { className: "weak" }, "No scenarios yet."),
  ];
}

/// One scenario: its title, shared rules, opening, characters and modifiers. Saved as typed.
function scenarioPage(id) {
  const back = backTo("Scenarios", () => ((scenes = null), up("scenarios")));
  if (!scene || scene.id !== id) {
    scene = { id, data: null, error: "", timer: null };
    const asked = scene;
    invoke("scenario_get", { id }).then(
      (data) => {
        data.characters = data.characters.map((character, i) => [...character, data.players[i] ?? "", data.genders[i] ?? "", data.groups[i] ?? [], data.real[i] ?? ""]);
        asked.data = data;
        if (scene === asked) show();
      },
      (e) => ((asked.error = `${e}`), scene === asked && show()),
    );
  }
  if (!scene.data) return [back, el("h2", {}, "Scenario"), el("p", { className: "weak" }, scene.error || "Reading…")];
  const data = scene.data;
  const heading = el("span", {}, data.title || "Untitled");
  const title = sceneText(() => data.title, (v) => ((data.title = v), (heading.textContent = v || "Untitled")), "Title");
  const summary = sceneArea(...bind(data, "summary"), "A line or two on what it is", 2);
  const tags = tagsBox(sceneText(() => (data.tags ?? []).join(", "), (v) => (data.tags = tagsOf(v)), "mystery, short"), { id });
  const actions = el("input", { type: "checkbox", checked: !!data.actions });
  actions.onchange = () => ((data.actions = actions.checked), sceneEdited());
  const shared = sceneArea(...bind(data, "shared"), "The setting and the rules of play", 6);
  const opening = sceneArea(...bind(data, "opening"), "What you say to start it", 3);

  const limit = meta.max_seats_limit;
  const [people, addPerson] = sceneList(data.characters, 0, {
    what: "character",
    called: "Character",
    name: [24, "Their name in the conversation: letters, digits and spaces"],
    words: ["Role: Guard\n\nWho they are, what they want, how they speak", 5],
    least: 1,
    most: limit,
    beside: (item) => [realOf(item), groupsOf(item), genderOf(item), playedBy(item)],
  });
  const [rules, addRule] = sceneList(data.modifiers, 1, {
    what: "modifier",
    called: "Modifier",
    name: [60, ""],
    words: ["A rule added to the shared ones when ticked", 3],
  });

  const start = el("button", {}, symbol("play"), "Start");
  start.onclick = () => startScene(id);
  const copy = el("button", { title: "A copy of this scenario to change" }, symbol("lucide/copy"), "Duplicate");
  copy.onclick = async () => {
    await flushScene();
    try {
      toScene(await invoke("scenario_copy", { id }));
    } catch (e) {
      sceneState(`Not copied: ${e}`);
    }
  };
  const remove = confirming(`Move this scenario to the ${BIN}`, () => `Move “${data.title}” to the ${BIN}?`, async () => {
    clearTimeout(scene.timer);
    scene.timer = null;
    try {
      await invoke("scenario_delete", { id });
      sceneNote = `${data.title} is in the ${BIN}.`;
      scene = null;
      scenes = null;
      forget(sceneKey(id));
      up("scenarios");
    } catch (e) {
      sceneState(`Not removed: ${e}`);
    }
  });
  return [
    back,
    el("h2", {}, heading),
    grid(
      ["Title", title, "The conversation's name when it starts"],
      ["Summary", summary, "Shown under the title where scenarios are listed"],
      ["Tags", tags, "Comma between tags. The lists narrow by them."],
      ["Shared rules", shared, "What every character is told"],
      ["Actions", actions, "Ticked when it starts: characters may show what they do between asterisks, which the voice leaves out"],
      ["Opening", opening, "Put in the message box when it starts, for you to send"],
    ),
    headed(
      "h3",
      "Characters",
      `Each is a seat. The agent beside the name plays it unless you pick another when it starts. A first line such as "Role: Guard" is shown beside the name there. Up to ${limit}.`,
      "The name, the voice and the words follow whether a character is a woman or a man. In any text but the summary, write {Ada: she|he} for what depends on Ada, the woman's word first; in Ada's own text {she|he} will do.",
      "Characters with the same word under Groups, such as Guards, can be spoken to at once: @guards. Comma between groups.",
      "A Real name is for one the others know by a number, such as a prisoner. You can change it when it starts, and a number is then drawn anew. Write it in the character's own text alone: the others are not told it.",
    ),
    people,
    el("div", { className: "buttons" }, addPerson),
    headed("h3", "Modifiers", "Rules ticked when it starts, added to the shared ones."),
    data.modifiers.length ? rules : el("p", { className: "weak" }, "No modifiers."),
    el("div", { className: "buttons" }, addRule),
    el("p", { className: "weak", id: "scene-state" }, ""),
    el("div", { className: "buttons ender" }, start, copy, remove),
  ];
}

/// The versions in `CHANGELOG.md`, newest first, each with its text in markdown: less the lines
/// above the first one, the link addresses at the end, and a version with nothing in it yet.
function versions(changelog) {
  const [, ...parts] = changelog.replace(/\r\n/g, "\n").replace(/^\[[^\]\n]+\]: .*$/gm, "").split(/^## /m);
  return parts
    .map((part) => {
      const [, name, date = ""] = part.match(/^\[?([^\]\n]+?)\]?(?: - (.*))?$/m);
      return { name, date, text: part.slice(part.indexOf("\n") + 1).trim() };
    })
    .filter(({ text }) => /^- /m.test(text));
}

/// The sections of `docs/dependencies.md`, each with its text in markdown: less the lines above the
/// first one and how the file is kept. Its lines are wrapped, which `markdown` would keep as breaks.
function dependencies(doc) {
  const [, ...parts] = doc.replace(/\r\n/g, "\n").split(/^## /m);
  return parts
    .map((part) => {
      const at = part.indexOf("\n");
      return { name: part.slice(0, at).trim(), text: part.slice(at + 1).trim().replace(/(?<=[^\n|])\n *(?=[^\s|#-])/g, " ") };
    })
    .filter(({ name }) => name !== "Keeping this right");
}

/// The pages of the app's settings as the sidebar lists them: each heading with its pages, by
/// key, name and icon.
const APP_PAGES = [
  ["App", [["general", "General", "sliders-horizontal"], ["you", "You", "user"], ["appearance", "Appearance", "palette"], ["workspace", "Workspace", "lucide/panel-right"], ["call", "Call", "phone"], ["phone", "Phone", "lucide/smartphone"], ["plugins", "Plugins", "lucide/puzzle"]]],
  ["Conversations", [["turns", "Turns & limits", "lucide/list-ordered"], ["prompt", "Prompt", "lucide/text-initial"], ["presets", "Presets", "scroll-text"], ["snippets", "Snippets", "text-quote"], ["scenarios", "Scenarios", "lucide/drama"], ["memories", "Memories", "lucide/brain"]]],
  [
    "Models",
    [["servers", "Servers", "custom"], ["agents", "Agents", "users"], ["seats", "New seats", "lucide/user-plus"], ["connectors", "Connectors", "plug"]],
  ],
  ["Data", [["transfer", "Import/Export", "arrow-down-up"]]],
];

/// The tabs of the Workspace page, each a page of its own under that one entry: key, name and icon.
const WORKSPACE_TABS = [
  ["workspace", "Files", "lucide/folder-tree"],
  ["workspace-editor", "Editor", "lucide/file-code"],
  ["workspace-terminal", "Terminals", "lucide/square-terminal"],
];
const inWorkspace = (key) => WORKSPACE_TABS.some(([tab]) => tab === key);
/// What a tab is called away from the page: "Workspace: Editor".
const workspaceTitle = (key) => `Workspace: ${WORKSPACE_TABS.find(([tab]) => tab === key)[1]}`;

/// Those there are now: less what belongs to a plugin that is off.
const appPages = () =>
  APP_PAGES.map(([heading, items]) => [
    heading,
    items.filter(([key]) => !pageOff(key)).map((each) => (each[0] === "call" && !pluginSet("voice") ? ["call", "Sound & hotkeys", "volume-2"] : each)),
  ]);

function nav() {
  $("about").classList.toggle("on", page === "about");
  $("seek").hidden = scope !== "app";
  if (scope === "conversation") return conversationNav();
  // An agent's own page counts as Agents. A seat of the conversation has no entry: its page is
  // opened from the conversation.
  const at = inWorkspace(page) ? "workspace" : kindOf(page)?.entry?.(page) ?? page;
  const item = (key, label, name) => {
    const button = el("button", { className: at === key ? "on" : "" }, symbol(name), label);
    button.onclick = () => ((page = key), key === "scenarios" && (scenes = null), show());
    return button;
  };
  $("nav").replaceChildren(
    ...appPages().flatMap(([heading, items]) => [el("small", {}, heading), ...items.map((each) => item(...each))]),
  );
}

// Finding a setting: the box over the sidebar of the app's settings.

/// What cannot be read off a page drawn for it: Scenarios asks the app for its list when drawn,
/// and the pages about one agent, server or connector ask for models, or are about nothing until
/// one is picked. These lead to the list such a page is opened from. The themes are no row.
const UNDRAWN = [
  ["memories", "", "Short facts seats remember across conversations: shared or one agent's, pinned or not, added, changed and deleted."],
  ["scenarios", "", "Characters, the rules they share, modifiers and an opening to start a conversation from."],
  ["appearance", "Theme", "Dark or light, and the colours that go with it. Custom lets you set each colour yourself: background, panels, text, buttons."],
  ["agents", "Name", "On an agent's page: what you and the other models call it."],
  ["agents", "Agent", "On an agent's page: the CLI or server its replies come from."],
  ["agents", "Voice", "On an agent's page."],
  ["agents", "Speed", "On an agent's page: how fast its voice speaks."],
  ["agents", "Model", "On an agent's page."],
  ["agents", "Thinking", "On an agent's page: how long it thinks before it answers."],
  ["agents", "Colour", "On an agent's page."],
  ["agents", "Icon", "On an agent's page."],
  ["agents", "Files", "On an agent's page: whether it may hand you files."],
  ["agents", "Instructions", "On an agent's page: for it alone."],
  ["agents", "Tags", "On an agent's page: what the lists group it by."],
  ["servers", "Address", "On a server's page: its URL."],
  ["servers", "Key", "On a server's page: the API key."],
  ["servers", "Model", "On a server's page: for a seat whose own is empty."],
  ["servers", "Tools", "On a server's page: how its seats get their connectors' tools."],
  ["servers", "Messages", "On a server's page: sent in turns, or as one transcript."],
  ["servers", "Headers", "On a server's page: sent with every request."],
  ["connectors", "Address", "On a connector's page: the MCP server's URL."],
  ["connectors", "Headers", "On a connector's page: sent to the MCP server."],
  ["connectors", "Seats", "On a connector's page: who may use it."],
  ["connectors", "Tools", "On a connector's page: the tools a model may call."],
];

/// What the ? beside a heading says.
const helpIn = (heading) => [...(heading?.children ?? [])].map((child) => child.about ?? "").join(" ").trim();

/// The rows and headings of a page, drawn or on show: what each is called, what else it says,
/// and where it is. A row without a label goes by the words of its tick box.
function rowsOf(nodes) {
  const rows = [];
  const walk = (node) => {
    if (!node.children) return;
    const row = gridRows.get(node);
    if (row) {
      const ticked = row.control.className === "check" ? row.control.textContent : "";
      rows.push({ name: row.label || ticked, about: [row.label && ticked, row.hint].filter(Boolean).join(". "), at: node, control: row.control });
    } else if (node.tagName === "H3") rows.push({ name: node.textContent, about: helpIn(node), at: node });
    else for (const child of node.children) walk(child);
  };
  nodes.forEach(walk);
  // A heading called as one of the rows is only in the way.
  const named = new Set(rows.filter((row) => row.control).map((row) => row.name));
  return rows.filter((row) => row.name && (row.control || !named.has(row.name)));
}

/// Every setting there is to find, read off the pages themselves: none of them is shown.
function settingsIndex() {
  const found = [];
  const add = (key, title, name, about, nth = 0) => found.push({ page: key, title, name, about, nth });
  const read = (key, title, drawn) => {
    // The page itself, with what it says first.
    const heads = drawn.flatMap((node) => [node, ...(node.className === "list-head" ? node.children : [])]);
    const about = helpIn(heads.find((node) => node.tagName === "H2")) || (drawn.find((node) => node.tagName === "P")?.textContent ?? "");
    add(key, title, "", about);
    const seen = new Map();
    for (const { name, about } of rowsOf(drawn)) {
      const nth = seen.get(name) ?? 0;
      seen.set(name, nth + 1);
      add(key, title, name, about, nth);
    }
  };
  const tabs = WORKSPACE_TABS.filter(([key]) => !pageOff(key)).map(([key]) => [key, workspaceTitle(key)]);
  for (const [key, title] of appPages().flatMap(([, items]) => items.flatMap((each) => (each[0] === "workspace" ? tabs : [each])))) {
    if (!UNDRAWN.some(([undrawn, name]) => undrawn === key && !name)) read(key, title, pages[key]());
    const there = ([, name]) => pluginSet("voice") || !["Voice", "Speed"].includes(name);
    for (const [undrawn, name, about] of UNDRAWN.filter(there)) if (undrawn === key) add(key, title, name, about);
    // Each agent, server and connector by its name, hidden in its list or not.
    if (key === "agents") draft.seat.forEach((seat, i) => add(seatKey(i), title, seat.name, "An agent's page."));
    if (key === "servers") meta.servers.forEach((server, i) => add(serverKey(i), title, `[${server.table}]`, `${server.name} ${server.url}`));
    if (key === "connectors") meta.connectors.forEach((link, i) => add(connectorKey(i), title, `[${link.name}]`, link.url));
    if (key === "plugins") for (const plugin of meta.plugins) read(pluginKey(plugin.id), plugin.name, pluginPage(plugin));
  }
  return found;
}

/// The settings that have every word typed, with at least one of them in the setting's own
/// words; those whose name has them all come first.
function seek(index, typed) {
  const words = typed.toLowerCase().split(/\s+/).filter(Boolean);
  const has = (text, some) => words[some ? "some" : "every"]((word) => text.toLowerCase().includes(word));
  const rank = ({ title, name, about }) => {
    if (!name) return has(title) ? 0 : has(`${title} ${about}`) ? 3 : null;
    if (has(name)) return 1;
    if (!has(`${title} ${name} ${about}`) || !has(`${name} ${about}`, true)) return null;
    return has(`${title} ${name}`) ? 2 : 3;
  };
  return index
    .map((each) => [rank(each), each])
    .filter(([at]) => at !== null)
    .sort(([a], [b]) => a - b)
    .map(([, each]) => each);
}

let index = null; // read when a search begins, and again for the next

/// Show what the box finds, in place of the sidebar's pages. An empty box shows the pages.
function drawSought() {
  const typed = $("seek").value.trim();
  if (!typed) index = null;
  $("nav").hidden = !!typed;
  $("sought").hidden = !typed;
  if (!typed) return $("sought").replaceChildren();
  index ??= settingsIndex();
  const buttons = seek(index, typed).map((each) => {
    const button = el("button", { title: each.about }, each.name ? `${each.title} · ${each.name}` : each.title);
    button.onclick = () => goTo(each);
    return button;
  });
  $("sought").replaceChildren(...(buttons.length ? buttons : [el("p", { className: "weak" }, "No setting matches.")]));
}

/// Empty the box. False if it was empty.
function unseek() {
  const box = $("seek");
  if (!box?.value) return false;
  box.value = "";
  drawSought();
  return true;
}

/// Open the page of a setting found, and go to its row.
function goTo({ page: key, name, nth }) {
  unseek();
  // The page of a server or connector starts from what is saved, not from another one's edits.
  if (key !== page && serverAt(key) >= 0) editing = null;
  if (key !== page && connectorAt(key) >= 0) linking = null;
  page = key;
  if (key === "scenarios") scenes = null;
  show();
  const row = rowsOf([...$("page").children]).filter((each) => each.name === name)[nth];
  if (!row) {
    $("page").tabIndex = -1;
    return $("page").focus();
  }
  (row.at.textContent ? row.at : row.control).classList.add("hit");
  row.at.scrollIntoView({ block: "center" });
  const stops = "input, select, textarea, button, summary";
  const stop = [row.control, ...(row.control?.querySelectorAll(stops) ?? [])].find((each) => each?.matches(stops) && !each.disabled) ?? row.at;
  if (stop === row.at) stop.tabIndex = -1;
  stop.focus({ preventScroll: true });
}

/// The arrows go through what was found, and Esc empties the box before it closes the settings.
function seekKeys(e) {
  if (e.key === "Escape") {
    if (!unseek()) return;
    e.preventDefault();
    e.stopPropagation();
    $("seek").focus();
    return;
  }
  const found = [...$("sought").querySelectorAll("button")];
  const at = found.indexOf(document.activeElement);
  if (e.key === "Enter" && at < 0) {
    e.preventDefault();
    found[0]?.click();
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const to = at + (e.key === "ArrowDown" ? 1 : -1);
    if (to === -1) $("seek").focus();
    else if (to >= 0) found[to]?.focus();
  }
}

/// The conversation's own pages, and a page for each seat that is in it.
function conversationNav() {
  const item = (key, label, name) => {
    const button = el("button", { className: page === key ? "on" : "" }, typeof name === "string" ? symbol(name) : name, label);
    button.onclick = () => ((page = key), show());
    return button;
  };
  // In seating order, as they answer.
  const seats = view.cast
    .map(([name]) => cast.findIndex((seat) => seat.name === name))
    .filter((i) => i >= 0)
    .map((i) => {
      const button = item(castKey(i), cast[i].name, iconOf(cast[i]));
      button.style.color = rgb(cast[i].colour);
      return [button, cast[i].name];
    });
  if (seats.length > 1) sortable(seats);
  $("nav").replaceChildren(
    el("small", {}, "Conversation"),
    item("people", "People", "users"),
    item("brief", "Instructions", "scroll-text"),
    item("flow", "Turns", "lucide/list-ordered"),
    item("prompt", "Prompt", "lucide/text-initial"),
    item("connectors", "Connectors", "plug"),
    item("projects", "Projects", "folder-code"),
    ...(seats.length ? [el("small", {}, "Seats"), ...seats.map(([button]) => button)] : []),
  );
}

/// The pages that are about one item of a list: whether `key` is such a page, the sidebar's
/// entry it counts as (none: it has its own, or none at all), whether its item is there to
/// show, its drawing, and whether the app's settings open on it again.
const KINDS = [
  { is: (key) => seatAt(key) >= 0, entry: () => "agents", known: (key) => draft.seat[seatAt(key)], draw: (key) => seatPage(seatAt(key)), reopens: true },
  { is: (key) => castAt(key) >= 0, known: (key) => cast[castAt(key)], draw: (key) => [...sourceStrip(castAt(key)), ...seatPage(-1, castAt(key))] },
  { is: (key) => serverAt(key) >= 0, entry: () => "servers", known: () => editing, draw: (key) => serverPage(serverAt(key)) },
  { is: (key) => connectorAt(key) >= 0, entry: () => "connectors", known: () => linking, draw: (key) => connectorPage(connectorAt(key)) },
  {
    is: (key) => !!keptOf(key),
    entry: (key) => KEPT[keptOf(key)[0]].list,
    known: (key) => scope === "app" && draft[keptOf(key)[0]][keptOf(key)[1]],
    draw: (key) => keptPage(...keptOf(key)),
    reopens: true,
  },
  { is: (key) => !!pluginOf(key), entry: () => "plugins", known: () => scope === "app", draw: (key) => pluginPage(pluginOf(key)) },
  { is: (key) => sceneOf(key) !== null, entry: () => "scenarios", known: () => scope === "app", draw: (key) => scenarioPage(sceneOf(key)), reopens: true },
];
const kindOf = (key) => KINDS.find((kind) => kind.is(key));

/// Where a control sits in the page, by its place among its parent's children all the way up,
/// and the control there now if it is still one of the same kind.
function placeOf(node) {
  const path = [];
  for (let at = node; at !== $("page"); at = at.parentElement) path.unshift([...at.parentElement.children].indexOf(at));
  return { path, tag: node.tagName, caret: [node.selectionStart, node.selectionEnd], scroll: node.scrollTop };
}
function controlAt({ path, tag }) {
  let at = $("page");
  for (const i of path) at = at?.children[i];
  return at?.tagName === tag ? at : null;
}
/// Put the focus back where `placeOf` found it, with the caret and the scrolling it had.
function refocus(place) {
  const control = controlAt(place);
  if (!control) return;
  control.focus();
  // Only text has a caret.
  if (typeof place.caret[0] === "number") control.setSelectionRange(...place.caret);
  control.scrollTop = place.scroll;
}

/// The kinds of input that are no text being typed.
const UNTYPED = ["button", "checkbox", "color", "radio", "range"];
/// Whether a box on the page is being typed in, or a list on it chosen from: drawing the page
/// again would take it away.
function busy() {
  if (selecting) return true;
  const at = document.activeElement;
  if (!at || !$("page").contains?.(at)) return false;
  return ["TEXTAREA", "SELECT"].includes(at.tagName) || (at.tagName === "INPUT" && !UNTYPED.includes(at.type));
}
/// Draw the page again if that was put off, once nothing on it is in use.
function catchUp() {
  if (stale && draft && !pressed && !busy()) show();
}

/// Drop the preset or snippet whose page is left if nothing was put in it. Those after it move up,
/// the one to be shown too.
function dropBlank() {
  const [kind] = (here && draft && keptOf(here.page)) || [];
  const at = kind ? draft[kind].indexOf(here.item) : -1;
  if (at < 0 || !blankKept(kind, here.item)) return;
  draft[kind].splice(at, 1);
  here = null;
  if (keptAt(kind, page) > at) page = keptKey(kind, keptAt(kind, page) - 1);
}

/// Draw the page on show.
function show() {
  // A scenario left is saved now, not when its timer runs out.
  if (scene && sceneOf(page) !== scene.id) leaveScene();
  if (here?.scope !== scope || here.page !== page) dropBlank();
  // A seat that has been removed leaves its page.
  const server = serverAt(page);
  if (server >= 0 && !editing) editing = meta.servers[server] ? structuredClone(meta.servers[server]) : null;
  const link = connectorAt(page);
  if (link >= 0 && !linking) linking = meta.connectors[link] ? editable(meta.connectors[link]) : null;
  const off = scope === "app" && pageOff(page);
  stale = false;
  const known = pages[page] || kindOf(page)?.known(page);
  if (off) page = "plugins";
  else if (!known) page = scope === "app" ? "agents" : "people";
  const moved = here?.scope !== scope || here.page !== page;
  if (moved) {
    remember(left());
    noted = null;
    justHidden.clear();
    if (page !== "brief") saveBrief();
    saveSummary();
    summing = null;
    saveWording();
  }
  here = { scope, page, of: view?.current ?? null, item: itemsOf(page)?.[0][itemsOf(page)[1]] };
  backButton();
  nav();
  sourced = null;
  const drawn = pages[page] ? pages[page]() : kindOf(page).draw(page);
  // Drawn again in place, the page keeps the focus on the control it was on.
  const held = !moved && $("page").contains?.(document.activeElement) ? placeOf(document.activeElement) : null;
  $("page").dataset.page = page;
  $("page").replaceChildren(...drawn);
  if (moved) $("page").scrollTop = 0;
  if (held) refocus(held);
  if (moved && page === "phone") askPhones();
  settingsSeen(view);
}

/// Add a page left to the trail.
function remember(place) {
  if (place) trail = [...trail, place].slice(-TRAIL);
}

/// Show the Back button while there is a page to go back to. Those that are gone, or are the one
/// on show, are dropped.
function backButton() {
  const stale = (place) => {
    const key = keyOf(place);
    return key === null || (place.scope === scope && key === page);
  };
  while (trail.length && stale(trail.at(-1))) trail.pop();
  const button = $("back");
  button.hidden = !trail.length;
  const last = trail.at(-1);
  if (!last) return;
  const where = last.scope === scope ? "" : last.scope === "app" ? " in the app settings" : " in this conversation";
  button.title = `Back to ${placeName(last)}${where} (Alt+Left)`;
}

/// The preview button follows the call: it stops the preview that is playing, and a new one
/// is only offered while nobody has the floor, since it would wait behind a reply.
function settingsSeen(view) {
  if (draft && scope === "conversation") follow(view);
  if (draft && view) fillNotes(view);
  if (draft) fillSummary(view);
  const play = $("preview");
  if (!play || !view) return;
  const playing = view.previewing === page;
  icon(play.querySelector(".icon"), playing ? "square" : "play");
  play.title = playing ? "Stop the preview" : "Hear this voice at this speed";
  play.disabled = !playing && view.busy;
}

/// The conversation's settings follow it: who came, went or was added is shown, and opening
/// another conversation closes them.
async function follow(view) {
  // A new conversation gets its number when it is first saved.
  if (openedFor !== null && view.current !== openedFor) return settingsClose();
  openedFor = view.current;
  const key = JSON.stringify([view.cast, view.absent, view.templates, view.full, view.connectors, view.projects]);
  if (key === seen) return;
  seen = key;
  const mine = loads;
  if (castEdited) await applyCast();
  if (loads !== mine) return;
  const fresh = await invoke("settings");
  if (!draft || loads !== mine) return;
  meta.fixed = fresh.fixed;
  // What was edited since it was asked for is kept, and so is the seat whose page is being typed
  // on: its controls write to the copy here. A seat keeps its place; new ones come last.
  const mineStill = (i) => cast[i] && (castEdited || (busy() && i === castAt(page)));
  cast = fresh.cast.map((seat, i) => (mineStill(i) ? cast[i] : seat));
  asRead.cast = structuredClone(fresh.cast);
  if (!busy()) return show();
  stale = true;
  nav();
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/// Take over what changed from `was` to `now`, but for what was edited here since `was`. In place:
/// the controls on the page write to these very objects.
function merge(mine, was, now) {
  for (const key of new Set([...Object.keys(was), ...Object.keys(now)])) {
    if (same(was[key], now[key])) continue;
    const [a, b, c] = [mine[key], was[key], now[key]];
    const inside = [a, b, c].every((each) => each && typeof each === "object") && (!Array.isArray(c) || (a.length === b.length && b.length === c.length));
    if (inside) merge(a, b, c);
    else if (!same(a, b)) continue;
    else if (key in now) mine[key] = structuredClone(c);
    else delete mine[key];
  }
}

/// A phone changed the settings or a seat: what is open here is a copy, which would undo that when
/// it is applied.
async function reread() {
  if (!draft) return;
  const mine = loads;
  const fresh = await invoke("settings");
  if (!draft || loads !== mine) return;
  // Copies of an agent's id and the like come with it, so nothing here counts as edited by that.
  merge(draft, asRead.draft, fresh.config);
  asRead.draft = structuredClone(fresh.config);
  // Somebody came or went as well: `follow` sees to that.
  if (fresh.cast.length === cast.length) {
    merge(cast, asRead.cast, fresh.cast);
    asRead.cast = structuredClone(fresh.cast);
  }
  meta.fixed = fresh.fixed;
  if (!busy() && !pressed) return show();
  stale = true;
  nav();
}

/// Open the window: `where` is "app" or "conversation". Open on the other one, it is closed
/// first, so what was edited there is applied, and the page left there can be gone back to.
/// `to` gives the page to show, once the settings are read. False if it was opened again
/// meanwhile: then the newer one is shown.
async function open(where = "app", to = null) {
  if ((!draft || scope !== where) && !(await load(where))) return false;
  page = to?.() ?? page;
  show();
  return true;
}

/// Read the settings and put the window on them. Nothing is changed until they are here, and
/// nothing at all, with false, when a newer load has started since.
async function load(where) {
  const mine = ++loads;
  if (draft) {
    dropBlank();
    remember(left());
    here = null;
    settingsClose(true);
  }
  await applying;
  if (loads !== mine) return false;
  // As it is before the settings are read: what changes in the meantime is for `follow` to see.
  const of = view?.current ?? null;
  const was = JSON.stringify([view?.cast, view?.absent, view?.templates, view?.full, view?.connectors, view?.projects]);
  const told = view?.brief ?? "";
  let fresh;
  try {
    fresh = await invoke("settings");
  } catch (e) {
    if (loads !== mine) return false;
    trail = [];
    here = null;
    throw e;
  }
  if (loads !== mine) return false;
  scope = where;
  openedFor = of;
  seen = was;
  brief = told;
  briefEdited = false;
  wordings = { ...view?.wordings };
  $("title").textContent = scope === "app" ? "Settings" : "This conversation";
  $("only-here").hidden = scope === "app";
  // The app settings open where they were left; the conversation's on who is in it.
  const appPage = (pages[page] && !["people", "brief", "flow"].includes(page)) || !!kindOf(page)?.reopens;
  page = scope === "app" ? (appPage ? page : "general") : "people";
  meta = fresh;
  editing = null;
  linking = null;
  draft = meta.config;
  cast = meta.cast;
  asRead = structuredClone({ draft, cast });
  castEdited = draftEdited = stale = false;
  $("saved").replaceChildren();
  $("settings").hidden = false;
  return true;
}

/// Close the window, applying a change that was still settling. False if it was not open.
/// With `back`, the pages left can still be gone back to.
function settingsClose(back = false) {
  if (!draft) return false;
  dropBlank();
  if (!back) {
    trail = [];
    here = null;
  }
  const pending = settling !== null;
  clearTimeout(settling);
  settling = null;
  const last = pending ? apply() : Promise.resolve();
  applying = last.catch(() => {});
  // Volumes that were tried out but never saved go back to what they were.
  last.then(async () => tryVolumes((await invoke("settings")).config));
  saveBrief();
  saveSummary();
  summing = null;
  saveWording();
  if (scene) leaveScene();
  scenes = null;
  invoke("hush");
  // An agent hidden or a server added may be all that was missing.
  applying.then(() => window.askSetup?.());
  $("settings").hidden = true;
  unseek();
  draft = noted = null;
  return true;
}

$("open-settings").onclick = $("me-settings").onclick = () => open("app");
$("to-app").onclick = () => open("app");
$("about").onclick = () => ((page = "about"), show());
$("close-x").onclick = () => settingsClose();
$("back").onclick = goBack;
$("seek").oninput = drawSought;
$("nav-side").addEventListener("keydown", seekKeys);
// As in a browser: Alt+Left and the mouse's back button, unless a question is in front.
const backHere = (e) => {
  if (!draft || $("ask")) return;
  e.preventDefault();
  goBack();
};
document.addEventListener("keydown", (e) => e.altKey && !e.ctrlKey && !e.shiftKey && e.key === "ArrowLeft" && backHere(e));
document.addEventListener("mouseup", (e) => e.button === 3 && backHere(e));
$("settings").addEventListener("pointerdown", (e) => {
  if (e.target === $("settings")) settingsClose();
  held = e.target.type === "range";
  pressed = true;
});
// After the click that the release makes.
const released = () => ((held = pressed = false), setTimeout(catchUp));
document.addEventListener("pointerup", released);
document.addEventListener("pointercancel", released);
$("page").addEventListener("focusout", () => setTimeout(catchUp));

// What the rest of the page calls.
window.settingsSeen = settingsSeen;
/// Open the settings on a page of them, such as "agents".
/// "seat:Name" opens the page of that seat of the conversation on screen.
/// "conversation" opens the conversation's own settings, "conversation:brief" one page of them.
/// "connectors" is the app's list of them, "conversation:connectors" the switches of this one,
/// "conversation:projects" the folders its seats may read.
window.settingsOpen = async (to) => {
  const mine = to.startsWith("seat:") || to.startsWith("conversation");
  await open(mine ? "conversation" : "app", () => {
    const own = to.startsWith("seat:") ? cast.findIndex((seat) => seat.name === to.slice(5)) : -1;
    return own >= 0 ? castKey(own) : mine ? (to.split(":")[1] ?? "people") : to;
  });
};
window.settingsClose = () => settingsClose();
window.phonesChanged = phonesChanged;
window.updateChanged = updateChanged;
window.updateAnswered = updateAnswered;
window.settingsChanged = reread;
})();
