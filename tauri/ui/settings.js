// The settings window. It edits a copy of the settings; a change is applied and saved once
// it has settled, so a slider being dragged or a name being typed is not applied at every step.

(() => {
/// How long an edited setting is left alone before it is applied and saved.
const SETTLE = 500;
/// How long the window says "Saved".
const SAVED_SHOWN = 2500;

let meta = null; // voices, a new seat of each agent, limits and the build line
let draft = null; // the settings being edited while the window is open; `draft.seat` is the list of seats
let cast = null; // the seats of the conversation on screen, edited in the same way
let castEdited = false; // they were edited and have not been applied yet
let draftEdited = false; // so were the settings
let page = "general";
let settling = null; // the timer of a change that has not been applied yet
let held = false; // a slider is held: a new size would move it under the pointer
let fading = null;

const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};
const hex = (c) => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
const unhex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const anyone = () => draft.seat.some((seat) => seat.enabled);
/// A seat's page is called by its place at the table: "seat-0". One of the conversation's own
/// seats is "cast-0".
const seatKey = (i) => `seat-${i}`;
const seatAt = (key) => (key.startsWith("seat-") ? Number(key.slice(5)) : -1);
const castKey = (i) => `cast-${i}`;
const castAt = (key) => (key.startsWith("cast-") ? Number(key.slice(5)) : -1);
const symbol = (name) => {
  const i = el("i", { className: "icon" });
  icon(i, name);
  return i;
};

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
  nav();
  footer();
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

/// Put the edited seats of the conversation into effect. A name that could not be had comes
/// back as it was.
async function applyCast() {
  castEdited = false;
  const sent = cast;
  const names = await invoke("edit_seats", { seats: sent }).catch(() => null);
  if (!names || sent !== cast || names.length !== cast.length) return;
  names.forEach((name, i) => (cast[i].name = name));
  nav();
  const box = $("seat-name");
  const at = castAt(page);
  if (box && at >= 0 && document.activeElement !== box) {
    box.value = cast[at].name;
    box.oninput(false);
  }
  showSaved();
}

/// Put the draft into effect. Settings with nobody enabled are never applied.
async function apply() {
  if (castEdited) await applyCast();
  if (!draftEdited || !anyone()) return;
  draftEdited = false;
  const sent = draft;
  const applied = await invoke("apply_settings", { config: sent }).catch(() => null);
  if (!applied) return;
  // A name that was taken comes back with a number. A name being typed is left alone.
  if (sent === draft && applied.names.length === draft.seat.length) {
    applied.names.forEach((name, i) => (draft.seat[i].name = name));
    nav();
    const box = $("seat-name");
    const at = seatAt(page);
    if (box && at >= 0 && document.activeElement !== box) {
      box.value = draft.seat[at].name;
      box.oninput(false);
    }
  }
  if (applied.saved) showSaved();
}

function showSaved() {
  const saved = $("saved");
  saved.replaceChildren(symbol("check"), "Saved");
  saved.className = "good";
  saved.style.opacity = 1;
  clearTimeout(fading);
  fading = setTimeout(() => (saved.style.opacity = 0), SAVED_SHOWN);
}

function footer() {
  if (anyone()) {
    if ($("saved").className === "bad") $("saved").replaceChildren();
    return;
  }
  clearTimeout(fading);
  $("saved").replaceChildren("Enable at least one model");
  $("saved").className = "bad";
  $("saved").style.opacity = 1;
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

/// A tick box. Ticking one can change what else is on the page, so the page is drawn again.
function check(get, set, label) {
  const input = el("input", { type: "checkbox", checked: get() });
  input.onchange = () => (set(input.checked), edited(), show());
  return el("label", { className: "check" }, input, label);
}

function grid(...rows) {
  const out = el("div", { className: "grid" });
  for (const [label, control, hint] of rows) {
    const top = control.tagName === "TEXTAREA";
    out.append(el("label", { title: hint ?? "", className: top ? "top" : "" }, label), control);
  }
  return out;
}

/// The dots are for the list of first words: the last-message list shows faces instead.
function dotsCheck() {
  const box = check(() => draft.list_dots, (v) => (draft.list_dots = v), "Dots for who took part");
  box.querySelector("input").disabled = draft.list_last;
  box.classList.toggle("weak", draft.list_last);
  return box;
}

const state = (on, off = "Off") =>
  el("span", { className: `state ${on ? "good" : "bad"}` }, on ? "On" : off);

// The pages.

const pages = {
  general: () => [
    el("h2", {}, "General"),
    grid(
      [
        "Volume",
        slider(() => draft.volume, (v) => (draft.volume = v), {
          min: 0,
          max: 100,
          show: (v) => `${v}%`,
          // Heard while the slider moves, before the change is saved.
          onInput: (percent) => invoke("set_volume", { percent }),
        }),
      ],
      [
        "Reply language",
        text(() => draft.reply_language, (v) => (draft.reply_language = v)),
        "The Kokoro voices only speak English well.",
      ],
      [
        "Instructions",
        area(() => draft.instructions, (v) => (draft.instructions = v), "Such as: keep it brief, or who you are"),
        "Added to what every model is told.",
      ],
    ),
  ],

  appearance: () => [
    el("h2", {}, "Appearance"),
    grid(
      [
        "Size",
        slider(() => draft.zoom, (v) => (draft.zoom = v), {
          min: meta.zoom[0],
          max: meta.zoom[1],
          step: 5,
          show: (v) => `${v}%`,
        }),
        "Text and controls. Changes when you let go.",
      ],
      ["Your colour", colourPick(() => draft.colour, (v) => (draft.colour = v)), "Your name, and @kriss in a message."],
      [
        "Messages",
        check(() => draft.colour_messages, (v) => (draft.colour_messages = v), "Colour the whole message"),
        "Off colours only the name.",
      ],
      [
        "Conversations",
        dotsCheck(),
        "In the list on the left, when it shows the first words.",
      ],
      [
        "",
        check(() => draft.list_last, (v) => (draft.list_last = v), "Last message and who sent it"),
        "Off shows the first words instead.",
      ],
    ),
  ],

  call: () => [
    el("h2", {}, "Call"),
    grid(
      [
        "Reply cap",
        slider(() => draft.reply_cap, (v) => (draft.reply_cap = v), { min: 1, max: meta.max_reply_cap, log: true }),
        "Most model replies after one thing you say.",
      ],
      [
        "Give up on a reply after",
        slider(() => draft.request_timeout_secs, (v) => (draft.request_timeout_secs = v), {
          min: 10,
          max: 180,
          show: (v) => `${v} s`,
        }),
      ],
    ),
  ],

  listening: () => [
    el("h2", {}, "Listening"),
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
        slider(() => draft.stt.silence_ms, (v) => (draft.stt.silence_ms = v), {
          min: 400,
          max: 2500,
          step: 50,
          show: (v) => `${v} ms`,
        }),
      ],
      [
        "Mic threshold",
        slider(() => draft.stt.threshold, (v) => (draft.stt.threshold = v), {
          min: 0.003,
          max: 0.08,
          step: 0.001,
          log: true,
        }),
        "Raise if background noise keeps opening the mic.",
      ],
    ),
  ],

  agents: () => {
    const on = draft.seat.filter((seat) => seat.enabled).length;
    const rows = el("div", { className: "grid agents" });
    draft.seat.forEach((seat, i) => {
      const label = el("span", { className: "named" }, symbol(seat.agent), seat.name);
      if (seat.enabled) label.style.color = rgb(seat.colour);
      else label.classList.add("weak");
      const more = el("button", { title: `Name, voice and model for ${seat.name}` }, symbol("settings"), "Settings");
      more.onclick = () => ((page = seatKey(i)), show());
      const drop = confirming(`Remove ${seat.name} from the table`, () => {
        invoke("hush");
        draft.seat.splice(i, 1);
        edited();
        show();
      });
      const voice = el("span", {}, seat.enabled ? voiceLabel(seat.voice) : "Not in new conversations");
      if (seat.enabled) voice.style.color = voiceColour(seat.voice);
      else voice.classList.add("weak");
      rows.append(
        check(() => seat.enabled, (v) => (seat.enabled = v), label),
        state(seat.enabled),
        voice,
        more,
        drop,
      );
    });
    // The same agent can sit more than once: each seat has its own name, voice and model.
    const full = draft.seat.length >= meta.max_seats;
    const add = meta.agents.map((fresh) => {
      const button = el("button", { disabled: full }, symbol("plus"), symbol(fresh.agent), fresh.name);
      button.title = full ? `The table holds ${meta.max_seats}` : `Add another ${fresh.name} to the table`;
      button.onclick = () => {
        draft.seat.push({ ...fresh, name: freeName(fresh.name), colour: randomColour() });
        page = seatKey(draft.seat.length - 1);
        edited();
        show();
      };
      return button;
    });
    return [
      el("h2", {}, "Agents"),
      el(
        "p",
        { className: "weak" },
        `${on} of ${draft.seat.length} join new conversations. Who is in the one on screen is set with the button in the bar above it.`,
      ),
      rows,
      el("div", { className: "pick add" }, el("span", { className: "weak" }, full ? `The table is full (${meta.max_seats}): remove a seat to add one` : "Add a seat"), ...add),
    ];
  },
};

/// A trash button that asks first: the first click turns it into "Remove?", a second one
/// within a few seconds does it. Moving away or waiting puts it back.
function confirming(title, act) {
  const button = el("button", { className: "drop", title }, symbol("trash-2"));
  let timer = 0;
  const reset = () => {
    clearTimeout(timer);
    timer = 0;
    button.classList.remove("asking");
    button.replaceChildren(symbol("trash-2"));
  };
  button.onclick = () => {
    if (timer) {
      reset();
      act();
      return;
    }
    button.classList.add("asking");
    button.replaceChildren(symbol("trash-2"), "Remove?");
    timer = setTimeout(reset, 4000);
  };
  button.onblur = reset;
  return button;
}

/// The name itself, or with the first number that makes it one no seat has: "Claude 2".
function freeName(name) {
  const tag = (text) => text.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
  const taken = new Set(draft.seat.map((seat) => tag(seat.name)));
  for (let n = 1; ; n++) {
    const tried = n === 1 ? name : `${name} ${n}`;
    if (!taken.has(tag(tried))) return tried;
  }
}

/// One seat's page: whether it takes part, its name, agent, voice, speed, model, colour and
/// instructions. `own` is the place of one of the conversation's own seats instead: it has
/// no switch and is not removed here, and its name stays once a line names it.
function seatPage(i, own = -1) {
  const mine = own >= 0;
  const key = mine ? castKey(own) : seatKey(i);
  const seat = mine ? cast[own] : draft.seat[i];
  const fixed = mine && meta.fixed.includes(seat.name);
  const heading = el("span", {}, seat.name);
  if (seat.enabled || mine) heading.style.color = rgb(seat.colour);

  const summary = el("summary", {}, `What ${seat.name} is told`);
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

  const agents = el("select");
  for (const fresh of meta.agents) {
    agents.append(el("option", { value: fresh.agent, selected: fresh.agent === seat.agent }, fresh.name));
  }
  agents.onchange = () => ((seat.agent = agents.value), edited(), show());

  const remove = el("button", { className: "remove" }, symbol("trash-2"), "Remove from the table");
  remove.onclick = () => {
    invoke("hush");
    draft.seat.splice(i, 1);
    page = "agents";
    edited();
    show();
  };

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

  const picked = colourPick(() => seat.colour, (v) => ((seat.colour = v), (heading.style.color = rgb(v))));

  const rows = grid(
    [
      "Name",
      name,
      fixed
        ? "It is named in this conversation, so its name stays."
        : "What you and the other models call it. Letters, digits and spaces; no two seats share one.",
    ],
    ["Agent", agents, "Where its replies come from."],
    ["Voice", el("div", { className: "pick" }, voices, play)],
    [
      "Speed",
      slider(() => seat.speed, (v) => (seat.speed = v), { min: 0.7, max: 1.5, step: 0.05, show: (v) => `${v.toFixed(2)}×` }),
    ],
    ["Model", text(() => seat.model, (v) => (seat.model = v), "the default")],
    ["Colour", picked, "Its name, and its tag in a message."],
    [
      "Instructions",
      area(() => seat.instructions, (v) => (seat.instructions = v), "Such as: play the sceptic, or be the funny one"),
      "For this seat alone, after the ones under General.",
    ],
  );
  if (mine) {
    const note = "Only in this conversation. What a new seat starts as is set under Agents.";
    return [el("h2", {}, heading), el("p", { className: "weak" }, note), rows];
  }

  // What the model is told is asked for when the box is opened: it follows the draft.
  const told = el("pre");
  const box = el(
    "details",
    {},
    summary,
    el("small", {}, "Built in, with your instructions at the end. Naming one model changes the sentence about tags."),
    told,
  );
  box.ontoggle = async () => {
    if (box.open) told.textContent = await invoke("told", { seat: i, config: draft }).catch(String);
  };

  return [
    el(
      "h2",
      {},
      check(() => seat.enabled, (v) => (seat.enabled = v), heading),
      state(seat.enabled, "Off · not in new conversations"),
    ),
    rows,
    box,
    remove,
  ];
}

function nav() {
  // An agent's entry has its own icon, in its colour, or weak while it is off.
  const item = (key, label, name, colour) => {
    const button = el("button", { className: page === key ? "on" : "" }, symbol(name), label);
    if (colour) button.style.color = rgb(colour);
    else if (colour === null) button.classList.add("out");
    button.onclick = () => ((page = key), show());
    return button;
  };
  $("nav").replaceChildren(
    el("small", {}, "App"),
    item("general", "General", "sliders-horizontal"),
    item("appearance", "Appearance", "palette"),
    item("call", "Call", "phone"),
    item("listening", "Listening", "mic"),
    el("small", {}, "Agents"),
    item("agents", "Overview", "users"),
    ...draft.seat.map((seat, i) =>
      seat.enabled
        ? item(seatKey(i), seat.name, seat.agent, seat.colour)
        : item(seatKey(i), `${seat.name} · off`, seat.agent, null),
    ),
    // The conversation's own seats: copies, changed here without touching the ones above.
    ...(cast.length ? [el("small", {}, "This conversation")] : []),
    ...cast.map((seat, i) => item(castKey(i), seat.name, seat.agent, seat.colour)),
  );
}

/// Draw the page on show.
function show() {
  // A seat that has been removed leaves its page.
  if (!pages[page] && !draft.seat[seatAt(page)] && !cast[castAt(page)]) page = "agents";
  nav();
  const own = castAt(page);
  $("page").replaceChildren(...(pages[page] ? pages[page]() : own >= 0 ? seatPage(-1, own) : seatPage(seatAt(page))));
  settingsSeen(view);
}

/// The preview button follows the call: it stops the preview that is playing, and a new one
/// is only offered while nobody has the floor, since it would wait behind a reply.
function settingsSeen(view) {
  const play = $("preview");
  if (!play || !view) return;
  const playing = view.previewing === page;
  icon(play.querySelector(".icon"), playing ? "square" : "play");
  play.title = playing ? "Stop the preview" : "Hear this voice at this speed";
  play.disabled = !playing && view.busy;
}

async function open() {
  if (draft) return;
  meta = await invoke("settings");
  draft = meta.config;
  cast = meta.cast;
  castEdited = draftEdited = false;
  $("build").textContent = meta.build;
  $("saved").replaceChildren();
  $("settings").hidden = false;
  show();
  footer();
}

/// Close the window, applying a change that was still settling. False if it was not open.
function settingsClose() {
  if (!draft) return false;
  const pending = settling !== null;
  clearTimeout(settling);
  settling = null;
  const last = pending ? apply() : Promise.resolve();
  // A volume that was tried out but never saved goes back to what it was.
  last.then(async () => invoke("set_volume", { percent: (await invoke("settings")).config.volume }));
  invoke("hush");
  $("settings").hidden = true;
  draft = null;
  return true;
}

$("open-settings").onclick = open;
$("close").onclick = settingsClose;
$("close-x").onclick = settingsClose;
$("defaults").onclick = async () => {
  if (castAt(page) >= 0) page = "agents";
  draft = await invoke("default_settings");
  invoke("set_volume", { percent: draft.volume });
  edited();
  show();
};
$("settings").addEventListener("pointerdown", (e) => {
  if (e.target === $("settings")) settingsClose();
  held = e.target.type === "range";
});
document.addEventListener("pointerup", () => (held = false));

// What the rest of the page calls.
window.settingsSeen = settingsSeen;
/// Open the settings on a page of them, such as "agents".
/// "seat:Name" opens the page of that seat of the conversation on screen.
window.settingsOpen = async (to) => {
  await open();
  const own = to.startsWith("seat:") ? cast.findIndex((seat) => seat.name === to.slice(5)) : -1;
  page = own >= 0 ? castKey(own) : to.startsWith("seat:") ? "agents" : to;
  show();
};
window.settingsClose = settingsClose;
})();
