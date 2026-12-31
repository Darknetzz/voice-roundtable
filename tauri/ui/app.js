// The page: draws what the engine reports (`state`, `level`) and sends back what is clicked.

const { invoke } = window.__TAURI__.core;
// Events for this window alone: each window shows a conversation of its own.
const listen = (name, run) => window.__TAURI__.webviewWindow.getCurrentWebviewWindow().listen(name, run);

// A seat's colour, darkened as much as the theme asks (`--seat-dim`) to be read on light ones.
const rgb = (c) => `color-mix(in oklab, rgb(${c[0]}, ${c[1]}, ${c[2]}), black var(--seat-dim))`;

let view = null;
// What each line on screen was drawn from, to redraw only the ones that changed.
let drawn = [];

document.querySelectorAll(".icon[data-icon]").forEach((el) => icon(el, el.dataset.icon));

/// An on/off button: red, with its other icon and label, while it is off.
/// An icon button that is on or off; what it does is in its tooltip.
function toggle(button, on, whenOn, whenOff) {
  const [name, label] = on ? whenOn : whenOff;
  icon(button.querySelector(".icon"), name);
  button.title = label;
  button.classList.toggle("off", !on);
}

/// A model's markdown as safe HTML. Nothing it wrote reaches the page unsanitised, and
/// pictures are left out: they would be fetched from wherever the model says.
function markdown(text) {
  const html = marked.parse(text, { gfm: true, breaks: true });
  return DOMPurify.sanitize(html, {
    USE_PROFILES: { html: true },
    FORBID_TAGS: ["img", "picture", "video", "audio", "style", "form", "input", "textarea", "select", "button"],
    FORBID_ATTR: ["style", "class", "id"],
  });
}

/// The tag for the whole table (`turns::EVERYONE`): no seat has it, and it has no colour.
const EVERYONE = "everyone";

/// Colour each @tag by who it names; a group's has no colour, as @everyone has none. Code and links are left as they are.
function colourTags(root, tags) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) =>
      node.parentElement.closest("code, pre, a") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  });
  const texts = [];
  while (walker.nextNode()) texts.push(walker.currentNode);
  for (const node of texts) {
    const parts = node.data.split(/@([\p{L}\p{N}_]+)/u);
    if (parts.length === 1) continue;
    const pieces = parts.map((part, i) => {
      if (i % 2 === 0) return document.createTextNode(part);
      if (part.toLowerCase() === EVERYONE) return tag(part);
      const named = part.toLowerCase();
      return tags.has(named) ? tag(part, tags.get(named)) : document.createTextNode(`@${part}`);
    });
    node.replaceWith(...pieces);
  }
}

/// Up to two capitals: "Ada Lovelace" is AL.
function initials(name) {
  return name
    .split(/\s+/)
    .map((word) => word[0] ?? "")
    .join("")
    .slice(0, 2)
    .toUpperCase();
}

const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

/// How long ago `at` (Unix ms) was: minutes, hours, days, then the date.
function ago(at) {
  const seconds = (Date.now() - at) / 1000;
  if (seconds < 45) return "just now";
  if (seconds < 3600) return relative.format(-Math.max(1, Math.round(seconds / 60)), "minute");
  if (seconds < 86400) return relative.format(-Math.round(seconds / 3600), "hour");
  if (seconds < 7 * 86400) return relative.format(-Math.round(seconds / 86400), "day");
  return new Date(at).toLocaleDateString();
}

// The times move on without the lines being drawn again.
setInterval(() => {
  for (const time of document.querySelectorAll("time[data-at]")) time.textContent = ago(Number(time.dataset.at));
  // At midnight the conversations are under other dates.
  if (view) conversations();
}, 30000);

/// How far work handed to a code agent got, in words.
const JOBS = { asked: "Waiting for you", running: "Running…", done: "Done", failed: "Failed", dropped: "Not run" };

/// The project a task names, if the conversation has it: seats need not mind capitals.
const shelfOf = (project) => view.projects.find((p) => p.name.toLowerCase() === project?.toLowerCase());

/// Who does the work handed to a project, by name.
function coderOf(project) {
  return shelfOf(project)?.coder === "codex" ? "Codex" : "Claude Code";
}

/// A message's buttons: Reply to a seat still here, or Edit (`messages.js`), React (`reactions.js`), and a ⋮ with the rest in
/// a menu. A private message or a model's note is never replied to in front of everyone.
function actions(shown) {
  const span = document.createElement("span");
  span.className = "acts";
  if (shown.who && shown.kind === "model" && !shown.locked) {
    span.append(rowButton("reply", `Reply, naming ${shown.who[0]}`, () => reply(shown, false)));
  }
  const list = [["Copy", () => navigator.clipboard.writeText(shown.text).catch((e) => console.error("Not copied:", e)), false, "clipboard-copy"]];
  if (shown.who) list.push([`Reply privately to ${shown.who[0]}`, () => reply(shown, true), false, "lock"]);
  if (view.remembers) list.push(["Remember this", () => rememberThis(shown), false, "lucide/brain"]);
  const gone = deleteEntry(shown);
  if (gone) list.push(null, gone);
  const more = rowButton("ellipsis-vertical", "More", () => {
    const at = more.getBoundingClientRect();
    popup({ clientX: at.left, clientY: at.bottom }, list);
    menuLine = more;
  });
  more.setAttribute("aria-haspopup", "menu");
  span.append(...reactButton(shown), ...editButton(shown), more);
  return span;
}
/// The ⋮ of the message whose menu is open, if one is.
let menuLine = null;

/// Start a reply to a message in the box, before what was typed there: to everyone with the
/// seat's tag, or to that seat alone. With the setting on, the message is quoted.
function reply(shown, alone) {
  const [name, tag] = shown.who;
  choose(alone ? name : null);
  const quote = view.reply_quote ? `${shown.text.replace(/^/gm, "> ")}\n\n` : "";
  const typed = $("typed");
  typed.value = quote + (alone ? "" : `@${tag} `) + typed.value;
  typed.setSelectionRange(typed.value.length, typed.value.length);
  typed.scrollTop = typed.scrollHeight;
  sendable();
}

function line(shown, tags, whole, picture) {
  const el = document.createElement("div");
  el.className = `line ${shown.kind}`;
  el.classList.toggle("locked", shown.locked);
  // The app's own messages carry error text and paths: shown as they are.
  if (shown.kind === "note") {
    el.append(...namedFirst(shown.text, shown.seat, shown.colour));
    if (shown.retry) {
      const again = document.createElement("button");
      again.className = "retry";
      again.append(symbol("lucide/rotate-ccw"), "Try again");
      const index = view.lines.indexOf(shown);
      again.onclick = () => invoke("retry", { index, edition: view.edition });
      el.append(again);
    }
    return el;
  }
  // Somebody was added to the conversation or taken out of it.
  if (shown.kind === "joined" || shown.kind === "left") {
    const who = document.createElement("span");
    who.textContent = shown.name;
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    el.append(who, shown.kind === "joined" ? " joined" : " left");
    return el;
  }
  // A tool a model used for its reply, and whether it failed.
  if (shown.kind === "tool") {
    const who = document.createElement("span");
    who.textContent = shown.name;
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    el.classList.toggle("failed", shown.text.includes("(failed:"));
    el.append(who, ` used ${shown.text}`);
    return el;
  }
  if (shown.kind === "command") return commandCard(el, shown);
  if (shown.kind === "output") return outputLine(el, shown);
  if (shown.kind === "remind" || shown.kind === "due") return reminderLine(el, shown);
  // How a seat voted: its choice, and on the next line why. A model's text, shown as text.
  if (shown.kind === "vote") {
    const [choice, why] = shown.text.split("\n");
    const who = make("span", "", shown.name);
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    el.append(who, " voted ", make("strong", "", choice), ...(why ? [`: ${why}`] : []));
    return el;
  }
  if (shown.kind === "tally") {
    el.append(symbol("lucide/vote"), ` ${shown.text}`);
    return el;
  }
  // Dice a seat had the app roll. What they were for is a model's text.
  if (shown.kind === "roll") {
    const who = make("span", "", shown.name);
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    el.append(symbol("lucide/dices"), who, ` ${shown.text}`);
    return el;
  }
  // Work handed to a project's code agent: who asked, the work, how far it got, and what you
  // may do about it. The work is a model's text: shown as text.
  if (shown.kind === "task") {
    const coder = coderOf(shown.project);
    const head = document.createElement("div");
    head.className = "name";
    const who = document.createElement("span");
    who.textContent = shown.name;
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    else opensYou(who);
    const state = document.createElement("span");
    state.className = `job ${shown.job}`;
    state.textContent = shown.queued ? "Next in line" : JOBS[shown.job];
    head.append(who, ` → ${coder} in ${shown.project}`, state);
    const text = document.createElement("div");
    text.className = "text";
    text.textContent = shown.text;
    el.append(head, text);
    const index = view.lines.indexOf(shown);
    const row = document.createElement("div");
    row.className = "pick";
    if (shown.job === "asked") {
      el.classList.toggle("waits", !shown.queued);
      const run = document.createElement("button");
      run.className = "accent run";
      run.append(symbol("play"), "Run");
      run.title = `Let ${coder} do this in ${shown.project}: it may change files there`;
      run.onclick = () => invoke("run_task", { index, edition: view.edition });
      const no = document.createElement("button");
      no.className = "refuse";
      no.append(symbol("x"), "Don't run");
      no.onclick = () => invoke("drop_task", { index, edition: view.edition });
      const always = document.createElement("button");
      always.className = "always";
      always.append(symbol("lucide/fast-forward"), `Always run in ${shown.project}`);
      always.title = `Run this, and from now on whatever a seat hands to ${coder} in ${shown.project}, without asking you. Projects in the conversation's settings turns it off`;
      always.onclick = () => invoke("always_run", { index, edition: view.edition });
      const shelf = shelfOf(shown.project);
      row.append(...(pluginOn("handoff") ? [run] : []), no, ...(pluginOn("handoff") && shelf && !shelf.alone ? [always] : []));
      el.append(row);
    } else if (shown.job === "running") {
      const stop = document.createElement("button");
      stop.className = "danger";
      stop.append(symbol("square"), "Stop");
      stop.onclick = () => invoke("drop_task", { index, edition: view.edition });
      row.append(stop);
      el.append(row);
    }
    return el;
  }
  if (shown.kind === "board") return boardLine(el, shown);
  if (shown.kind === "remember") return memoryCard(el, shown);
  // What the code agent said when the work was done.
  if (shown.kind === "worked") {
    const head = document.createElement("div");
    head.className = "name";
    head.textContent = `${shown.name} in ${shown.project}`;
    if (shown.usage) head.append(took(shown.usage));
    const text = document.createElement("div");
    text.className = "text";
    text.innerHTML = markdown(shown.text);
    el.append(head, text);
    return el;
  }
  // You set the instructions for the conversation, or took them away. Their text is folded
  // away: the panel above the transcript shows the ones in force.
  if (shown.kind === "brief") {
    const label = document.createElement("strong");
    label.textContent = shown.text ? "Instructions set" : "Instructions taken away";
    if (!shown.text) {
      el.append(label);
      return el;
    }
    const fold = document.createElement("details");
    const summary = document.createElement("summary");
    summary.append(label);
    const text = document.createElement("div");
    text.textContent = shown.text;
    fold.append(summary, text);
    el.append(fold);
    return el;
  }
  // Something that happens is nobody's: a line across the transcript, without a name. Seen by
  // one seat alone it is drawn as any private message, which says who that is.
  if (shown.deed === "happened" && !shown.locked) {
    el.className = "line happened";
    const text = make("div", "text");
    text.innerHTML = markdown(shown.text);
    colourTags(text, tags);
    el.append(text);
    if (shown.files?.length) el.append(files(shown.files));
    el.append(...reactionRow(shown));
    const row = make("div", "name");
    if (shown.at) {
      const time = make("time", "", ago(shown.at));
      time.dataset.at = shown.at;
      time.title = new Date(shown.at).toLocaleString();
      row.append(time);
    }
    if (shown.edited) row.append(make("time", "", "edited"));
    row.append(actions(shown));
    el.append(row);
    return el;
  }
  const name = document.createElement("div");
  name.className = "name";
  // Before the name: a model's own icon, or your picture or initials.
  const badge = document.createElement("i");
  if (shown.icon) {
    badge.className = "icon";
    icon(badge, shown.icon);
  } else if (shown.kind === "me" && picture) {
    badge.className = "picture";
    badge.textContent = picture;
  } else {
    badge.className = "initials";
    badge.textContent = initials(shown.name);
  }
  const sender = make("span", "", badge, shown.name);
  name.append(shown.seat ? opens(sender, shown.seat) : opensYou(sender));
  // Its role, or its agent and model: the whole of it in the tooltip.
  if (shown.title) {
    const plays = make("span", "plays", shown.title[0]);
    plays.title = shown.title[1];
    name.append(plays);
  }
  // Who a note or a private message is for, in their own colour; the words between in neither.
  if (shown.link) name.append(make("span", "link", shown.link));
  if (shown.other) {
    // A group has no page of its own to open.
    const group = shown.kind === "aside" && !isSeat(shown.other[0]);
    const other = group ? make("span", "", shown.other[0]) : nameLink(...shown.other);
    // A seat's private message is for you.
    name.append(shown.kind === "model" ? opensYou(other) : other);
  }
  // Only you and that one model see a private message: said with a pill after the name.
  if (shown.locked) {
    const pill = document.createElement("span");
    pill.className = "private";
    const lock = symbol("lock");
    pill.append(lock, "Private");
    name.append(pill);
  }
  if (shown.deed === "ooc") name.append(make("span", "private", "Out of character"));
  if (shown.deed === "vote") name.append(make("span", "private", symbol("lucide/vote"), "To a vote"));
  // At the right edge: its reasoning, when it was said and the tokens it took. The buttons shown when
  // it is pointed at go before them, where the room kept for those is no hole at the edge.
  const meta = make("span", "meta");
  const reasoning = shown.thought ? thought(shown) : null;
  if (reasoning) meta.append(reasoning.button);
  if (shown.edited) meta.append(make("time", "", "edited"));
  if (shown.at) {
    const time = document.createElement("time");
    time.dataset.at = shown.at;
    time.textContent = ago(shown.at);
    time.title = new Date(shown.at).toLocaleString();
    meta.append(time);
  }
  if (shown.usage) meta.append(took(shown.usage));
  name.append(actions(shown), meta);
  if (shown.colour) {
    name.style.color = rgb(shown.colour);
    // The bubble is tinted with the speaker's colour.
    el.style.setProperty("--tint", rgb(shown.colour));
  }

  const text = document.createElement("div");
  text.className = ["did", "happened"].includes(shown.deed) ? "text deed" : "text";
  text.innerHTML = markdown(shown.text);
  // Notes keep their grey text; only the name is in the speaker's colour.
  if (whole && shown.colour && shown.kind !== "aside") text.style.color = rgb(shown.colour);
  colourTags(text, tags);
  // The tag a reply ended on was taken out of its text: shown here instead.
  if (shown.to) {
    const last = text.lastElementChild?.tagName === "P" ? text.lastElementChild : text;
    last.append(" ", tag(shown.to[0], shown.to[1]));
  }
  el.append(name);
  if (reasoning) el.append(reasoning.body);
  el.append(shown.kind === "aside" && view.fold_notes ? folded(shown, "Note", text) : text);
  if (shown.files?.length) el.append(files(shown.files));
  el.append(...reactionRow(shown));
  return el;
}

/// Folded text under a line's name. Which are open is kept by the line's time, speaker and
/// label, so a redraw leaves them so.
const unfolded = new Set();
const foldKey = (shown, label) => `${shown.at}:${shown.name}:${shown.other?.[0] ?? ""}:${label}`;
function folded(shown, label, body) {
  const key = foldKey(shown, label);
  const fold = document.createElement("details");
  fold.className = "fold";
  fold.open = unfolded.has(key);
  fold.ontoggle = () => (fold.open ? unfolded.add(key) : unfolded.delete(key));
  const summary = document.createElement("summary");
  summary.textContent = label;
  fold.append(summary, body);
  return fold;
}

/// The lines whose reasoning was opened by hand, or folded where the setting shows it opened.
const turned = new Set();
/// The reasoning a seat showed before its reply, folded unless the setting says otherwise: the
/// button that opens it, for the line's header, and the text.
function thought(shown) {
  const key = foldKey(shown, `Thinking ${view.unfold_thinking}`);
  // A model's text: through markdown(), as its reply is.
  const body = make("div", "text thought");
  body.innerHTML = markdown(shown.thought);
  const button = make("button", "thinks", symbol("chevron-right"), "Thinking");
  const open = (on) => {
    body.hidden = !on;
    button.setAttribute("aria-expanded", on);
    button.title = on ? "Hide what it thought" : "Show what it thought before this reply";
  };
  button.onclick = () => {
    open(body.hidden);
    if (body.hidden === view.unfold_thinking) turned.add(key);
    else turned.delete(key);
  };
  open(turned.has(key) !== view.unfold_thinking);
  return { button, body };
}

/// A count of tokens, short: 950, 12.4k, 1.2M.
const short = (n) => (n < 1000 ? `${n}` : n < 999_950 ? `${(n / 1000).toFixed(1)}k` : `${(n / 1e6).toFixed(1)}M`);
const tokens = (usage) => usage.input + usage.output;
const added = (rows) => {
  const sum = { input: 0, cached: 0, output: 0 };
  for (const [, usage] of rows) for (const part in sum) sum[part] += usage[part];
  return sum;
};

/// How full a seat's context is, from what its last reply was sent: in words, and as a share of what
/// its model takes when that is known.
const sizeOf = (n) => short(n).replace(".0", "");
const shareOf = ({ tokens, window: most }) => (most ? Math.round((tokens / most) * 100) : null);
const heldOf = (held) => `Context: ${sizeOf(held.tokens)}${held.window ? ` of ${sizeOf(held.window)} tokens` : " tokens; its model's size is not known"}`;
/// The same, small, with a warning colour once little is left.
function fullness(held) {
  const share = shareOf(held);
  return el("small", { className: share >= 80 ? "fill high" : "fill", textContent: share === null ? sizeOf(held.tokens) : `${share}%` });
}

/// The tokens a line took, beside its time.
function took(usage) {
  const { input, cached, output } = usage;
  return el("small", {
    className: "took",
    textContent: `${short(tokens(usage))} tokens`,
    title: `${input.toLocaleString()} sent, ${cached.toLocaleString()} of them from the cache · ${output.toLocaleString()} written`,
  });
}

/// The seats' tokens in this conversation, as a button that shows whose they are.
function spent() {
  const { seats = [], handed = [] } = view.usage ?? {};
  if (!seats.length && !handed.length) return [];
  const button = el("button", { id: "spent", title: "Tokens used in this conversation", onclick: spentTable });
  button.append(symbol("lucide/coins"), `${seats.length ? short(tokens(added(seats))) : "Handed-off"} tokens`);
  return [button];
}

function spentTable() {
  const { seats, handed } = view.usage;
  const held = new Map(view.usage.held);
  const row = (name, { input, cached, output }, className = "", context = "") =>
    make("tr", className, make("th", "", name), ...[input, cached, output].map((n) => make("td", "", n.toLocaleString())), make("td", "", context));
  const context = (name) => {
    const now = held.get(name);
    if (!now) return "";
    const most = now.window ? ` of ${sizeOf(now.window)} · ` : "";
    return make("span", "", `${sizeOf(now.tokens)}${most}`, now.window ? fullness(now) : "");
  };
  const table = make("table", "");
  table.append(make("tr", "head", ...["", "Sent", "Of it cached", "Written", "Context"].map((name) => make("th", "", name))));
  const link = (seat) => {
    const name = opens(seatName(seat), seat[0]);
    const go = name.onclick;
    name.onclick = (e) => (unask(), go(e));
    return name;
  };
  table.append(...seats.map(([seat, usage]) => row(link(seat), usage, "", context(seat[0]))));
  if (seats.length > 1) table.append(row("All seats", added(seats), "sum"));
  // Work handed off is a code agent's, not the talk's: kept out of the seats' sum.
  if (handed.length) table.append(make("tr", "head", el("th", { colSpan: 5, textContent: "Handed off" })));
  table.append(...handed.map(([name, usage]) => row(name, usage)));
  const close = el("button", { textContent: "Close", onclick: unask });
  const note = "Replies that finished and came with a count. What an agent's CLI adds of its own is in what was sent. Context is what the last reply was sent, of what the model takes.";
  overlay(make("section", "", make("h3", "", "Tokens used"), table, make("p", "", note), make("div", "buttons", close)), "spent");
  close.focus();
}

/// The icon a file is shown with, by what it is or by its name.
const FILE_ICONS = { image: "lucide/image", pdf: "lucide/file-text", text: "lucide/file" };
function fileIcon(kind, name) {
  if (kind) return FILE_ICONS[kind];
  if (/\.(png|jpe?g|gif|webp)$/i.test(name)) return FILE_ICONS.image;
  return /\.pdf$/i.test(name) ? FILE_ICONS.pdf : FILE_ICONS.text;
}

/// A file as a chip: its icon and name, as text.
function chip(name, kind) {
  const el = document.createElement("span");
  el.className = "chip";
  const label = document.createElement("span");
  label.className = "label";
  label.textContent = name;
  el.title = name;
  el.append(symbol(fileIcon(kind, name)), label);
  return el;
}

/// The files attached to a line: pictures shown small, the rest as chips. A click opens one.
function files(names) {
  const row = document.createElement("div");
  row.className = "files";
  row.append(
    ...names.map((name) => {
      const el = chip(name);
      const open = () => invoke("open_file", { name }).catch((e) => (el.title = String(e)));
      el.onclick = open;
      if (PICTURE.test(name)) {
        pictureOf(name).then((url) => {
          if (!url) return;
          // A picture that comes in at the bottom keeps the transcript scrolled to the end.
          const box = $("transcript");
          const atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
          const img = document.createElement("img");
          img.onload = () => atBottom && (box.scrollTop = box.scrollHeight);
          img.className = "picture";
          img.src = url;
          img.alt = name;
          img.title = name;
          img.onclick = () => enlarge(url, name, open);
          el.replaceWith(img);
        });
      }
      return el;
    }),
  );
  return row;
}

/// Pictures the page shows: the app's own copy of an image or an SVG drawing, as a blob URL,
/// never anything a model's text names. One fetch per file and conversation.
const PICTURE = /\.(png|jpe?g|gif|webp|svg)$/i;
const pictures = new Map();
let picturesOf = null;
function pictureOf(name) {
  if (!pictures.has(name)) {
    const type = /\.svg$/i.test(name) ? "image/svg+xml" : "";
    pictures.set(
      name,
      invoke("picture", { name }).then(
        (bytes) => URL.createObjectURL(new Blob([bytes], { type })),
        () => null,
      ),
    );
  }
  return pictures.get(name);
}

/// Another conversation's pictures go: their URLs are let go.
function forgetPictures() {
  if (picturesOf === view.current) return;
  for (const url of pictures.values()) url.then((u) => u && URL.revokeObjectURL(u));
  pictures.clear();
  picturesOf = view.current;
}

/// A picture at full size over the window: Esc or a click closes it, Open opens the file.
function enlarge(url, name, open) {
  const img = document.createElement("img");
  img.src = url;
  img.alt = name;
  if (/\.svg$/i.test(name)) img.className = "svg";
  const label = document.createElement("span");
  label.textContent = name;
  const button = document.createElement("button");
  button.textContent = "Open";
  button.onclick = (e) => (e.stopPropagation(), open(), unask());
  const bar = document.createElement("div");
  bar.className = "bar";
  bar.append(label, button);
  const frame = document.createElement("figure");
  frame.append(img, bar);
  frame.onclick = (e) => e.stopPropagation();
  overlay(frame, "enlarged").onclick = unask;
}

// The files attached to the message being typed. A paste or drop that is refused says why
// here until the next change.
let attachedKey = "";
let attachProblem = "";
function attachedChips() {
  const key = JSON.stringify([view.attached, attachProblem]);
  if (key === attachedKey) return;
  attachedKey = key;
  const box = $("attached");
  box.hidden = !view.attached.length && !attachProblem;
  box.replaceChildren(
    ...view.attached.map(([name, kind, size], index) => {
      const el = chip(name, kind);
      const weight = document.createElement("span");
      weight.className = "size";
      weight.textContent = size;
      const drop = document.createElement("button");
      drop.title = "Remove";
      const x = symbol("x");
      drop.append(x);
      drop.onclick = () => invoke("unattach", { index });
      el.append(weight, drop);
      return el;
    }),
  );
  if (attachProblem) {
    const problem = document.createElement("span");
    problem.className = "problem";
    problem.textContent = attachProblem;
    box.append(problem);
  }
}

/// Attach a pasted or dropped file: its bytes go as they are, its name in a header.
async function attachFile(file) {
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const name = encodeURIComponent(file.name || "pasted.png");
    await invoke("attach_bytes", bytes, { headers: { name } });
    attachProblem = "";
  } catch (e) {
    attachProblem = String(e);
  }
  attachedChips();
}

/// Attach the picture on the clipboard, if there is one.
async function pastePicture() {
  try {
    const bytes = await invoke("clipboard_image");
    if (bytes.byteLength) await attachFile(new File([bytes], "pasted.png"));
  } catch (e) {
    toast(e);
  }
}

$("attach").onclick = (e) => {
  e.stopPropagation();
  attachProblem = "";
  attachedChips();
  // At the button, not the pointer: pressed from the keyboard there is none.
  const { left, top } = e.currentTarget.getBoundingClientRect();
  const at = { clientX: left, clientY: top };
  popup(at, [
    ["Files…", () => invoke("attach_pick"), false, "lucide/paperclip"],
    ["A conversation…", () => pickConversation(at), false, "lucide/message-square-text"],
  ]);
};

/// Pick an earlier conversation to attach, by its title or who is in it. The app writes it out,
/// without what was private, and says how much that is.
async function pickConversation(at) {
  const sizes = new Map(await invoke("conversation_sizes"));
  const found = view.history.filter((c) => c.id !== view.current && sizes.has(c.id));
  const attach = async (id) => {
    try {
      await invoke("attach_conversation", { id });
      attachProblem = "";
    } catch (e) {
      attachProblem = String(e);
    }
    attachedChips();
  };
  const entry = (c) => [
    `${c.title} · ${c.age} · ${sizes.get(c.id)}`,
    () => attach(c.id),
    false,
    c.archived ? "archive" : c.character ? "lucide/drama" : "lucide/message-square",
  ];
  if (!found.length) return popup(at, ["No earlier conversation to attach"]);
  const about = "Without private messages, notes and reasoning";
  const search = (typed) => {
    const words = typed.toLowerCase().split(/\s+/);
    const hay = (c) => [c.title, ...c.cast.map(([name]) => name)].join("\n").toLowerCase();
    const fit = found.filter((c) => words.every((word) => hay(c).includes(word))).map(entry);
    return fit.length ? fit : ["No match"];
  };
  popup(at, [about, ...found.map(entry)], search);
}

// A pasted picture or file is attached; pasted text goes in the box as usual.
$("typed").addEventListener("paste", (e) => {
  const pasted = [...(e.clipboardData?.files ?? [])];
  // Linux' web view tells of a paste but gives no picture: the app looks for one.
  if (LINUX && !pasted.length && !e.clipboardData?.getData("text/plain")) return pastePicture();
  if (!pasted.length) return;
  e.preventDefault();
  pasted.forEach(attachFile);
});

// Files dropped anywhere on the window are attached.
document.addEventListener("dragover", (e) => {
  if (!e.dataTransfer?.types.includes("Files")) return;
  e.preventDefault();
  document.body.classList.add("dropping");
});
document.addEventListener("dragleave", (e) => {
  if (!e.relatedTarget) document.body.classList.remove("dropping");
});
document.addEventListener("drop", (e) => {
  document.body.classList.remove("dropping");
  const dropped = [...(e.dataTransfer?.files ?? [])];
  if (!dropped.length) return;
  e.preventDefault();
  dropped.forEach(attachFile);
});

function draw(next) {
  // The window's first: it may have been made for a conversation moved out of another.
  if (!view) takeMoved(next);
  view = next;
  // Another conversation: what is typed stays with the one it was typed in.
  const draft = drafts.show(view, { text: $("typed").value, to: dm });
  if (draft) fill(draft);
  // A call on a phone: the button takes it here, and its mute switches are the phone's.
  const away = view.call_place;
  drawStatus(away ? `${view.status} · call on ${away}` : view.status);
  // Before the status: the icon of the model that is thinking or speaking, in its colour.
  const [symbol, colour] = view.floor ?? [];
  $("floor").hidden = !symbol;
  if (symbol) {
    icon($("floor"), symbol);
    $("floor").style.color = rgb(colour);
  }

  const call = $("call");
  const ends = view.live && !away;
  icon(call.querySelector(".icon"), ends ? "phone-off" : "phone");
  // An icon alone: the phone, red while in a call. No call with nobody at the table.
  const empty = !view.cast.length;
  call.title = away ? `Take the call here from ${away}` : ends ? "End call" : empty ? "Add someone first" : view.mic_broken ? "No call: the microphone cannot be used" : "Start call";
  call.ariaLabel = away ? call.title : ends ? "End call" : "Start call";
  call.classList.toggle("off", ends);
  call.disabled = !view.live && (view.mic_broken || empty);

  // The mic belongs to a call: shown beside your name only while one is on.
  $("mic").hidden = !ends;
  const voice = pluginOn("voice");
  $("call").hidden = !voice;
  // While a call is on a phone, sound is switched there.
  $("sound").hidden = !view.volumes;
  toggle($("mic"), view.mic_on, ["mic", "Mute the microphone"], ["mic-off", "Microphone muted: unmute"]);
  $("mic").disabled = view.mic_broken;
  toggle(
    $("sound"),
    view.sound_on,
    ["volume-2", "Volume · right click mutes"],
    ["volume-x", "Sound muted · right click unmutes"],
  );
  $("scenario").hidden = !pluginOn("scenarios");
  // You, by name and picture, on the settings button.
  const [me, mine] = view.me;
  $("me-name").textContent = me;
  $("me-face").textContent = view.picture || initials(me);
  $("me-face").className = view.picture ? "picture" : "initials";
  $("me-face").style.background = view.picture ? "" : rgb(mine);

  // Cut off is there only while a model has the floor.
  $("cut").hidden = !view.busy;
  window.settingsSeen?.(view);
  window.boardPane?.();
  window.work?.seen?.();
  if (settingsFor !== null && settingsFor === view.current) {
    settingsFor = null;
    window.settingsOpen("conversation");
  }
  conversations();
  cast();
  brief();
  addressing();

  const transcript = $("transcript");
  const atBottom = transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 40;
  const lines = $("lines");
  const tags = new Map(view.tags);
  // The colours are part of what a line was drawn from: a new setting redraws them all.
  const style = JSON.stringify([view.tags, view.whole, view.picture, view.fold_notes, view.unfold_thinking, view.remembers, view.projects.map((p) => [p.name, p.coder, p.alone])]);
  forgetPictures();
  view.lines.forEach((shown, i) => {
    const key = JSON.stringify(shown) + style;
    if (drawn[i] === key) return;
    const el = line(shown, tags, view.whole, view.picture);
    // Drawn again where it was (a reply growing), it does not fade in a second time.
    if (i < lines.children.length) (el.classList.add("again"), lines.children[i].replaceWith(el));
    else lines.append(el);
    drawn[i] = key;
  });
  while (lines.children.length > view.lines.length) lines.lastElementChild.remove();
  drawn.length = view.lines.length;
  // The menu of a message drawn again or gone knows it by a place that may be another's now.
  if (menuLine && !menuLine.isConnected) unmenu();
  siteCards();
  queued();
  attachedChips();
  emptied();
  if (atBottom) transcript.scrollTop = transcript.scrollHeight;
}

/// Each thing the app needs, by the name `setup` gives it: what it is, how to get it, and where
/// that is told.
const MODELS = "https://gitlab.roste.org/claude/voice-roundtable#build";
const NEEDS = {
  speech: ["Speech recognition", "Download the Whisper model into the models folder.", "How", MODELS],
  voice: ["Voices", "Download the Kokoro model and its voices into the models folder.", "How", MODELS],
  microphone: ["Microphone", `Plug one in and make it the default in ${LINUX ? "the system's" : "Windows'"} sound settings. Typing works without.`],
  claude: ["Claude", "Install Claude Code and sign in.", "Claude Code", "https://code.claude.com/docs/en/setup"],
  gpt: ["GPT", LINUX ? "Install Codex and sign in." : "Install Codex from the Microsoft Store and sign in.", "Codex", "https://developers.openai.com/codex"],
  grok: ["Grok", "Install Grok's CLI and sign in.", "Grok's CLI", "https://docs.x.ai/build/overview"],
  providers: ["Servers", "Only for Gemini, DeepSeek and servers of your own: add one under Settings, Servers."],
};
/// How to sign in to a CLI that is there but signed out.
const SIGN_INS = { claude: "claude auth login" };
let needs = []; // what `setup` said last
let neededFor = null; // the conversation it was asked for

/// Nothing said yet: the way to the conversation's settings, and while something needed is
/// missing the list of what there is. The app's own notes, such as of a model it could not
/// load, do not count as said.
function emptied() {
  const silent = !view.queued.length && view.lines.every((line) => line.kind === "note");
  if (!silent) neededFor = null;
  else if (neededFor !== (view.current ?? "new")) askSetup();
  const lacking = silent && needs.some((need) => need.needed && !need.found);
  $("setup").hidden = !lacking;
  $("empty").classList.toggle("listed", lacking);
  $("empty").hidden = !lacking && (view.lines.length > 0 || view.queued.length > 0);
}

/// Ask again what there is: something may have been put in place since.
function askSetup() {
  neededFor = view.current ?? "new";
  invoke("setup").then((found) => {
    if (JSON.stringify(found) === JSON.stringify(needs)) return;
    needs = found;
    drawSetup();
    emptied();
  });
}
window.addEventListener("focus", () => view && !$("empty").hidden && askSetup());

function drawSetup() {
  const rows = needs.map(({ name, found, needed, signed_out }) => {
    const [label, how, place, url] = NEEDS[name];
    const mark = symbol(found ? "check" : needed ? "x" : "lucide/minus");
    const about = found ? "Found" : how;
    const row = el("li", { className: found ? "found" : needed ? "lacking" : "" }, mark, el("strong", {}, label), el("span", {}, about));
    if (signed_out) row.lastChild.replaceChildren("Not signed in. Run ", el("code", {}, SIGN_INS[name]), " in a terminal.");
    else if (!found && url) row.lastChild.append(" ", el("a", { href: url, title: url }, place));
    return row;
  });
  // Signing in is seen when the window is looked at again; the rest is looked for at the start alone.
  const restart = needs.some((need) => need.needed && !need.found && !need.signed_out);
  $("setup").replaceChildren(
    el("h3", {}, "Something is missing"),
    el("ul", {}, ...rows),
    el("p", { className: "weak" }, `${restart ? "Start the app again once it is in place. " : ""}An agent you do not use can be hidden under Settings, Agents.`),
  );
}

// What was typed while a model had the floor. It goes in when that reply ends, or at once
// with Send now, which cuts the model off.
let waiting = "";

/// Take a waiting message back into the box, before what is typed there; its files are attached again.
async function recall(index) {
  const text = await invoke("unqueue", { index });
  if (text == null) return;
  const typed = $("typed");
  const now = typed.value.trim();
  typed.value = now ? `${text}\n${now}` : text;
  sendable();
  typed.focus();
  typed.setSelectionRange(text.length, text.length);
}

function queued() {
  const key = JSON.stringify(view.queued);
  if (key === waiting) return;
  waiting = key;
  $("queued").replaceChildren(
    ...view.queued.map((said, index) => {
      const el = document.createElement("div");
      el.className = "line queued";
      const name = document.createElement("div");
      name.className = "name";
      const label = document.createElement("span");
      label.textContent = "Queued";
      const now = document.createElement("button");
      now.textContent = "Send now";
      now.title = "Cut in with this message";
      now.onclick = () => invoke("send_now", { index });
      const back = rowButton("lucide/undo-2", "Cancel: back to the message box", () => recall(index));
      name.append(label, now, back);
      const text = document.createElement("div");
      text.className = "text";
      text.textContent = said;
      el.append(name, text);
      return el;
    }),
  );
}

// The saved conversations down the left side, archived ones folded away below them. Its ⋮
// button or a right click opens its menu.
let renaming = null;
let showArchived = false;
let showOlder = false;
let listed = "";

// The search over the list and its filters, kept while the window is open. `found` holds what the
// app found for `finding`, by id, with the words around it; null until it has answered.
let finding = "";
let found = null;
let searches = 0;
let searchedAt = "";
let searchSoon = null;
const filters = { seats: new Set(), agents: new Set(), tags: new Set(), projects: false, scene: "all", archived: false };
const filtered = () => filters.seats.size || filters.agents.size || filters.tags.size || filters.projects || filters.scene !== "all" || filters.archived;

/// Ask the app which conversations have every word typed. An answer to an older search is dropped.
async function search() {
  const typed = finding;
  const asked = ++searches;
  searchedAt = JSON.stringify(view.history.map((c) => c.changed));
  let hits = [];
  try {
    hits = await invoke("search_conversations", { typed });
  } catch (e) {
    console.error("Not searched:", e);
  }
  if (asked !== searches || typed !== finding) return;
  found = new Map(hits.map((hit) => [hit.id, hit.snippet]));
  conversations();
}

$("find-conv").oninput = () => {
  finding = $("find-conv").value.trim();
  clearTimeout(searchSoon);
  if (!finding) {
    searches++;
    found = null;
    return conversations();
  }
  searchSoon = setTimeout(search, 200);
};
$("find-conv").onkeydown = (e) => {
  if (e.key !== "Escape" || !$("find-conv").value) return;
  e.stopPropagation();
  $("find-conv").value = "";
  $("find-conv").oninput();
};

/// Whether a conversation passes the filters and the search.
function shows(c) {
  if (c.archived && !filters.archived) return false;
  if (filters.projects && !c.projects.length) return false;
  if (filters.scene === "only" && !c.character) return false;
  if (filters.scene === "none" && c.character) return false;
  if (filters.seats.size && !c.cast.some(([name]) => filters.seats.has(name))) return false;
  if (filters.agents.size && !c.agents.some((agent) => filters.agents.has(agent))) return false;
  if (!hasTags(c, filters.tags)) return false;
  return !finding || !found || found.has(c.id);
}

/// The filters as a menu, drawn again where it was after each change.
function filterMenu(at) {
  const check = (on) => (on ? "check" : null);
  const flip = (act) => () => {
    act();
    conversations();
    filterMenu(at);
  };
  const toggle = (set, value) => flip(() => (set.has(value) ? set.delete(value) : set.add(value)));
  const seats = [...new Set(view.history.flatMap((c) => c.cast.map(([name]) => name)))].sort((a, b) => a.localeCompare(b));
  const agents = [...new Set(view.history.flatMap((c) => c.agents))].sort((a, b) => a.localeCompare(b));
  const tags = conversationTags();
  const scene = (value, label) => [label, flip(() => (filters.scene = value)), false, check(filters.scene === value)];
  const { group, age } = listing();
  const arrange = (what, now, options) => options.map(([value, label]) => [label, flip(() => arrangeList({ [what]: value })), false, check(now === value)]);
  popup(at, [
    ["Group by", arrange("group", group, LIST_GROUPS), false, "lucide/layers"],
    ["Hide older than", arrange("age", age, LIST_AGES), false, "lucide/history"],
    null,
    ...(seats.length ? [["Seats", seats.map((name) => [name, toggle(filters.seats, name), false, check(filters.seats.has(name))]), false, "users"]] : []),
    ...(agents.length ? [["Agents", agents.map((name) => [name, toggle(filters.agents, name), false, check(filters.agents.has(name))]), false, "lucide/bot"]] : []),
    ...(tags.length ? [["Tags", tags.map((tag) => [tag, toggle(filters.tags, tag.toLowerCase()), false, check(filters.tags.has(tag.toLowerCase()))]), false, "lucide/tag"]] : []),
    ["Scenarios", [scene("all", "All"), scene("only", "Only scenarios"), scene("none", "No scenarios")], false, "lucide/drama"],
    ["With projects", flip(() => (filters.projects = !filters.projects)), false, check(filters.projects) ?? "folder-code"],
    ["Archived too", flip(() => (filters.archived = !filters.archived)), false, check(filters.archived) ?? "archive"],
    ...(filtered()
      ? [
          null,
          [
            "Clear filters",
            flip(() => {
              filters.seats.clear();
              filters.agents.clear();
              filters.tags.clear();
              Object.assign(filters, { projects: false, scene: "all", archived: false });
            }),
            false,
            "x",
          ],
        ]
      : []),
  ]);
}

$("filter-conv").onclick = (e) => {
  e.stopPropagation();
  const at = e.currentTarget.getBoundingClientRect();
  filterMenu({ clientX: at.left, clientY: at.bottom });
};

/// A small button with only an icon, shown when the row is pointed at.
function rowButton(name, title, act) {
  const button = document.createElement("button");
  button.className = "bin";
  button.title = title;
  button.append(symbol(name));
  button.onclick = (e) => {
    e.stopPropagation();
    act(e);
  };
  return button;
}

/// Every tag the conversations have, each once, sorted.
const conversationTags = () => tagged(view.history).groups.map(([tag]) => tag);

/// The folders of the list that are folded, by name in lower case. Kept in `localStorage`, which the
/// windows share.
function foldedFolders() {
  try {
    const kept = JSON.parse(localStorage.getItem("folded-folders"));
    return new Set(Array.isArray(kept) ? kept : []);
  } catch {
    return new Set();
  }
}
/// Fold a folder or open it. One that is gone is forgotten.
function foldFolder(name, folded) {
  const there = new Set(view.history.flatMap((c) => (c.folder ? [c.folder.toLowerCase()] : [])));
  const kept = new Set([...foldedFolders()].filter((one) => there.has(one)));
  if (folded) kept.add(name.toLowerCase());
  else kept.delete(name.toLowerCase());
  localStorage.setItem("folded-folders", JSON.stringify([...kept]));
}

/// The folders that are pinned, by name in lower case. Kept as the folded ones are.
function pinnedFolders() {
  const kept = keptAs("pinned-folders");
  return new Set(Array.isArray(kept) ? kept : []);
}
/// List a folder before the others, or among them again. One that is gone is forgotten.
function pinFolder(name, on) {
  const there = new Set(view.history.flatMap((c) => (c.folder ? [c.folder.toLowerCase()] : [])));
  const kept = new Set([...pinnedFolders()].filter((one) => there.has(one)));
  if (on) kept.add(name.toLowerCase());
  else kept.delete(name.toLowerCase());
  localStorage.setItem("pinned-folders", JSON.stringify([...kept]));
  conversations();
}
/// Whether the conversations pinned are folded away under their heading.
const pinsFolded = () => localStorage.getItem("pins-folded") === "1";
const foldPins = (folded) => localStorage.setItem("pins-folded", folded ? "1" : "0");

/// The dates of the list that are folded, by the keys `dated` gives them. Kept as the folders are.
function foldedDates() {
  const kept = keptAs("folded-dates");
  return new Set(Array.isArray(kept) ? kept : []);
}
function foldDate(key, folded) {
  const kept = foldedDates();
  if (folded) kept.add(key);
  else kept.delete(key);
  localStorage.setItem("folded-dates", JSON.stringify([...kept]));
}

/// The heading of a group in the list, which a click folds or opens. Folded, it shows what goes on in
/// it as a conversation does.
function foldRow(name, inside, folded, [shut, opened], what, count, fold) {
  const row = make("div", "kept folder");
  if (folded) {
    row.classList.toggle("on", inside.some((c) => c.id === view.current));
    row.classList.toggle("calling", inside.some((c) => c.calling));
    row.classList.toggle("working", inside.some((c) => c.working && !c.calling) && !inside.some((c) => c.calling));
    row.classList.toggle("unread", inside.some((c) => unread.has(c.id)));
  }
  const open = el("button", { className: "title", title: `${folded ? "Open" : "Fold"} ${what}` });
  open.ariaExpanded = `${!folded}`;
  open.append(symbol(folded ? shut : opened), make("span", "called", name), make("span", "count", count));
  open.onclick = () => {
    fold(!folded);
    conversations();
  };
  row.append(open);
  return row;
}

/// A folder's heading, with its menu. `all` is how many are in it, with those too old to be listed.
function folderRow(name, inside, folded, all) {
  const count = all > inside.length ? `${inside.length} of ${all}` : `${all}`;
  const row = foldRow(name, inside, folded, ["lucide/folder", "lucide/folder-open"], "the folder", count, (shut) => foldFolder(name, shut));
  const pinned = pinnedFolders().has(name.toLowerCase());
  if (pinned) {
    const mark = symbol("lucide/pin");
    mark.classList.add("project-mark");
    mark.title = "Pinned";
    row.append(mark);
  }
  // All that is in it, the pinned ones listed above and those too old to be listed too.
  const held = () => view.history.filter((c) => !c.archived && c.folder?.toLowerCase() === name.toLowerCase());
  return withMenu(row, () => [
    [pinned ? "Unpin folder" : "Pin folder", () => pinFolder(name, !pinned), false, pinned ? "lucide/pin-off" : "lucide/pin"],
    ["Rename folder…", () => folderBox("Rename the folder", name, "Rename", (to) => renameFolder(name, to)), false, "pencil"],
    ["Take apart", () => invoke("rename_folder", { from: name, to: "" }), false, "lucide/folder-minus", null, "Its conversations go back to the list. None is deleted."],
    null,
    ...groupEntries(name, held()),
  ]);
}

/// Give a group's heading a menu, opened by its ⋮ button or a right click. `list` makes what is in it.
function withMenu(row, list) {
  const menu = (at) => popup(at, list());
  row.oncontextmenu = (e) => {
    e.preventDefault();
    e.stopPropagation();
    menu(e);
  };
  const more = rowButton("ellipsis-vertical", "More", (e) => {
    const at = e.currentTarget.getBoundingClientRect();
    menu({ clientX: at.left, clientY: at.bottom });
  });
  row.append(more);
  return row;
}

/// Give a folder another name. It stays folded and pinned if it was; made one with another, it is as that
/// one is.
function renameFolder(from, to) {
  const folds = foldedFolders();
  const pins = pinnedFolders();
  const name = to.trim().replace(/\s+/g, " ").toLowerCase();
  const there = view.history.some((c) => c.folder?.toLowerCase() === name);
  // Before the app is told, so that the list is never drawn with it open.
  if (folds.has(from.toLowerCase()) && !there) localStorage.setItem("folded-folders", JSON.stringify([...folds, name]));
  if (name && pins.has(from.toLowerCase()) && !there) localStorage.setItem("pinned-folders", JSON.stringify([...pins, name]));
  return invoke("rename_folder", { from, to });
}

/// A small box over the window with one thing to type: Enter or the button hands it to `save`.
/// `ready` says whether it can be saved.
function typeBox(title, typed, field, verb, save, ready = () => true) {
  const keep = el("button", {}, verb);
  const look = () => (keep.disabled = !ready(typed.value));
  keep.onclick = () => {
    unask();
    save(typed.value);
  };
  typed.addEventListener("input", look);
  typed.onkeydown = (e) => {
    if (e.key !== "Enter" || e.isComposing) return;
    e.preventDefault();
    if (!keep.disabled) keep.click();
  };
  look();
  overlay(make("section", "type-box", el("h3", {}, title), field, make("div", "buttons", el("button", { onclick: unask }, "Cancel"), keep)));
  typed.focus();
}
/// Ask for a folder's name.
function folderBox(title, name, verb, save) {
  const typed = el("input", { type: "text", value: name, maxLength: 30, spellcheck: false, ariaLabel: "Folder" });
  typeBox(title, typed, typed, verb, save, (value) => value.trim());
  typed.select();
}
/// Change a conversation's tags.
function tagsOfConversation({ id, title, tags }) {
  const typed = el("input", { type: "text", value: tags.length ? `${tags.join(", ")}, ` : "", spellcheck: false, placeholder: "work, ideas", ariaLabel: "Tags, comma between them" });
  const about = make("p", "weak", "Comma between tags. The list can be filtered by them.");
  typeBox(`Tags of “${title}”`, typed, make("div", "", tagInput(typed, conversationTags), about), "Save", (value) =>
    invoke("tag_conversation", { id, tags: tagsOf(value) }));
}

/// Who is in a conversation, as dots in their colours.
function dots(cast) {
  const span = document.createElement("span");
  span.className = "dots";
  for (const [, colour] of cast) {
    const dot = document.createElement("i");
    dot.style.background = rgb(colour);
    span.append(dot);
  }
  return span;
}

/// Who is in it, as up to four round faces in their colours with their agent's icon; one
/// grey face while nobody is.
function avatars(cast) {
  const box = document.createElement("span");
  const shown = cast.slice(0, 4);
  box.className = `faces n${Math.max(shown.length, 1)}`;
  if (!shown.length) shown.push(["", null, "user"]);
  for (const [name, colour, agent] of shown) {
    const face = document.createElement("i");
    face.className = "face";
    if (colour) face.style.background = rgb(colour);
    if (agent) {
      face.append(symbol(agent));
    } else face.textContent = name.slice(0, 1);
    box.append(face);
  }
  return box;
}

/// A conversation as a chat app lists it: who took part, who said the last message (or the
/// title it was given) and how long ago, and below, the start of that message. With no
/// message yet, its title over an empty line.
function lastMessage(open, { title, named, ago, last, cast, tags }) {
  open.classList.add("two");
  const text = document.createElement("span");
  text.className = "text";
  const top = document.createElement("span");
  top.className = "top";
  const who = document.createElement("span");
  who.className = "who";
  who.textContent = named || !last ? title : last[0][0];
  if (!named && last) who.style.color = rgb(last[0][1]);
  const when = document.createElement("span");
  when.className = "ago";
  when.textContent = ago;
  top.append(who, when);
  const snippet = document.createElement("span");
  snippet.className = "snippet";
  snippet.textContent = last ? last[1] : "\u00a0";
  text.append(top, snippet);
  if (tags.length && view.list_tags === "badges") text.append(tagBadges(tags));
  open.append(avatars(cast), text);
}

function row(conversation) {
  const { id, title, age, archived, withheld, muted, pinned, cast, last, tags } = conversation;
  // The one on screen may have projects it has not been saved with yet.
  const projects = id === view.current ? view.projects.map((p) => p.name) : conversation.projects;
  const character = id === view.current ? view.character : conversation.character;
  const el = document.createElement("div");
  el.className = "kept";
  el.classList.toggle("on", id === view.current);
  el.classList.toggle("calling", conversation.calling);
  el.classList.toggle("working", conversation.working && !conversation.calling);
  el.classList.toggle("unread", unread.has(id));
  el.classList.toggle("selected", selection.has(id));
  const open = document.createElement("button");
  open.className = "title";
  if (selection.size) open.ariaPressed = `${selection.has(id)}`;
  const two = !!view.last;
  el.classList.toggle("two", two);
  // What a search found in it stands in for its last message, under its title: anyone may have said it.
  const hit = finding && found?.get(id);
  if (two) lastMessage(open, hit ? { ...conversation, named: true, last: [conversation.last?.[0] ?? ["", null], hit] } : conversation);
  else {
    const line = make("span", "called", view.dots ? dots(cast) : "", title);
    open.append(line);
    if (tags.length && view.list_tags === "badges") open.append(tagBadges(tags));
  }
  open.title = cast.length ? `${age} · ${cast.map(([name]) => name).join(", ")}` : age;
  if (hit && !two) open.title = `${hit}\n${open.title}`;
  if (tags.length && view.list_tags !== "hidden") open.title += `\nTags: ${tags.join(", ")}`;
  open.onclick = (e) => {
    if (e.shiftKey) return selectTo(id);
    if (e.ctrlKey) return select(id);
    unselect();
    selectedFrom = id;
    // One shown in another window brings that window forward.
    if (conversation.elsewhere) return invoke("open_conversation", { id });
    if (id !== view.current) leaving("Opening another conversation", () => invoke("open_conversation", { id }));
  };
  // The middle button opens it in a window of its own, and does not scroll. Shift selects no text.
  // Nothing is returned: false would stop the press, and with it a drag.
  open.onmousedown = (e) => {
    if (e.button === 1 || e.shiftKey) e.preventDefault();
  };
  open.onauxclick = (e) => e.button === 1 && inWindow(id);
  el.oncontextmenu = (e) => {
    e.preventDefault();
    e.stopPropagation();
    menu(e, conversation);
  };
  if (renaming === id) {
    el.append(naming(id, title));
    return el;
  }
  const more = rowButton("ellipsis-vertical", "More", (e) => {
    const at = e.currentTarget.getBoundingClientRect();
    menu({ clientX: at.left, clientY: at.bottom }, conversation);
  });
  const marks = [];
  const mark = (name, tip, kind = "going-mark") => {
    const el = document.createElement("i");
    el.className = `icon ${kind}`;
    icon(el, name);
    el.title = tip;
    marks.push(el);
  };
  if (conversation.calling) mark("lucide/phone", "In the call");
  else if (conversation.working) mark("lucide/loader-circle", "Working");
  if (conversation.elsewhere) mark("lucide/app-window", "Open in another window");
  if (archived && filters.archived) mark("archive", "Archived", "project-mark");
  // Among the pinned ones the heading says it.
  if (pinned && (archived || finding || filtered())) mark("lucide/pin", "Pinned", "project-mark");
  if (muted) mark("lucide/bell-off", "Muted: no sound when a message comes", "project-mark");
  if (withheld && !character) mark("lucide/eye-off", "Kept from other conversations", "project-mark");
  if (character) mark("lucide/drama", "A scenario: its seats play characters", "project-mark");
  if (projects.length) mark("folder-code", `Projects: ${projects.join(", ")}`, "project-mark");
  el.append(open, ...marks, more);
  return el;
}

/// The box a conversation's title is typed into. Enter or a click elsewhere keeps it, Esc
/// does not. An empty title gives back the one it had by itself.
function naming(id, title) {
  const box = document.createElement("input");
  box.className = "naming";
  box.value = title;
  box.maxLength = 120;
  box.spellcheck = false;
  const done = (keep) => {
    if (renaming !== id) return;
    renaming = null;
    if (keep && box.value.trim() !== title) invoke("rename_conversation", { id, title: box.value });
    conversations();
  };
  box.onclick = (e) => e.stopPropagation();
  box.onblur = () => done(true);
  box.onkeydown = (e) => {
    e.stopPropagation();
    if (e.key === "Enter") done(true);
    if (e.key === "Escape") done(false);
  };
  return box;
}

/// The entries of a menu: each a label, what it does (or a list of entries, for a submenu
/// opened from it), whether it is the dangerous one, an icon, a colour and a text shown while it is
/// pointed at. `null` is a line between groups, a string a line of text.
function entries(box, list) {
  for (const entry of list) {
    if (!entry) {
      box.append(Object.assign(document.createElement("hr"), { className: "rule" }));
      continue;
    }
    if (typeof entry === "string") {
      box.append(Object.assign(document.createElement("span"), { className: "note", textContent: entry }));
      continue;
    }
    const [label, act, danger, symbol, colour, text] = entry;
    const button = document.createElement("button");
    if (colour) button.style.color = colour;
    if (text) peek(button, text);
    if (symbol) {
      const i = document.createElement("i");
      i.className = "icon";
      icon(i, symbol);
      button.append(i);
    }
    button.append(label);
    button.classList.toggle("danger", !!danger);
    if (Array.isArray(act)) {
      const more = document.createElement("i");
      more.className = "icon more";
      icon(more, "chevron-right");
      button.append(more);
      const wrap = document.createElement("div");
      wrap.className = "sub";
      const inner = document.createElement("div");
      inner.className = "submenu";
      entries(inner, act);
      button.onclick = (e) => e.stopPropagation();
      wrap.append(button, inner);
      box.append(wrap);
      continue;
    }
    button.onclick = (e) => {
      e.stopPropagation();
      unmenu();
      act(e);
      conversations();
    };
    box.append(button);
  }
}

/// A menu at the pointer, kept inside the window with its submenus (`fitMenu`).
/// With `search`, a box on top: what is typed there shows `search(typed)` in place of `list`.
function popup(at, list, search) {
  unmenu();
  const box = document.createElement("div");
  box.id = "menu";
  if (search) {
    const find = Object.assign(document.createElement("input"), { type: "search", className: "find", placeholder: "Search", spellcheck: false });
    const body = Object.assign(document.createElement("div"), { className: "found" });
    find.onclick = (e) => e.stopPropagation();
    find.oninput = () => {
      body.replaceChildren();
      entries(body, find.value.trim() ? search(find.value.trim()) : list);
      fitMenu(box);
    };
    // Enter takes the first match.
    find.onkeydown = (e) => {
      if (e.key !== "Enter") return;
      e.preventDefault();
      body.querySelector(":scope > button")?.click();
    };
    entries(body, list);
    box.append(find, body);
  } else {
    entries(box, list);
  }
  document.body.append(box);
  box.style.left = `${Math.min(at.clientX, innerWidth - box.offsetWidth - 4)}px`;
  box.style.top = `${at.clientY}px`;
  fitMenu(box);
  box.querySelector("input.find")?.focus();
}

/// Move a menu up until it ends inside the window. Its submenus open to the right, or to the left
/// when there is no room, and as far up as they need; one taller than the window scrolls.
function fitMenu(box) {
  box.style.top = `${Math.max(4, Math.min(parseFloat(box.style.top), innerHeight - box.offsetHeight - 4))}px`;
  const right = box.getBoundingClientRect().right;
  for (const sub of box.querySelectorAll(".submenu")) {
    sub.style.display = "flex";
    sub.classList.toggle("left", right + sub.offsetWidth > innerWidth - 4);
    sub.classList.toggle("tall", sub.offsetHeight > innerHeight - 8);
    const { top, bottom } = sub.getBoundingClientRect();
    const over = Math.min(bottom - (innerHeight - 4), top - 4);
    if (over > 0) sub.style.top = `${sub.offsetTop - over}px`;
    sub.style.display = "";
  }
}

/// What an export can be saved as, for a menu: `act` gets the one chosen.
const formats = (act) => [
  ["Markdown", () => act("markdown"), false, "file-text"],
  ["JSON", () => act("json"), false, "braces"],
];

/// Put a conversation on the clipboard as it would be exported.
async function copy(id, format) {
  try {
    await navigator.clipboard.writeText(await invoke("export_text", { id, format }));
  } catch (e) {
    console.error("Not copied:", e);
  }
}

/// Delete a conversation, once the user has said so.
function deleting(id, title) {
  const gone = () => {
    drafts.forget(id);
    invoke("delete_conversation", { id });
  };
  askDelete(`Delete “${title}”? Its messages and attached files are gone for good.`, () => {
    if (id === view.current) leaving("Deleting this conversation", () => interrupting("Deleting this conversation", gone));
    else gone();
  });
}

/// Open a conversation in a window of its own. The one on screen moves there, with what is typed and
/// not sent, and this window shows an empty one.
function inWindow(id) {
  if (id !== view.current) return invoke("open_window", { id });
  leaving("Moving this conversation to a new window", async () => {
    // Drafts are each window's own: the new one takes this from the storage the windows share.
    const draft = { text: $("typed").value, to: dm };
    const typed = draft.text || draft.to.length;
    if (typed) localStorage.setItem(`moved-${id}`, JSON.stringify(draft));
    try {
      await invoke("open_window", { id });
    } catch (e) {
      localStorage.removeItem(`moved-${id}`);
      return toast(`Not opened: ${e}`);
    }
    // It is in the box until this window has drawn the empty one, and filed after.
    if (drafts.shown({ current: id })) fill({ text: "", to: [] });
    drafts.forget(id);
  });
}

/// What was typed in conversation `one` in the window it moved from, filed for this one to show.
function takeMoved(one) {
  const name = `moved-${one.current}`;
  const draft = localStorage.getItem(name);
  if (!draft) return;
  localStorage.removeItem(name);
  drafts.file(one, JSON.parse(draft));
}

/// The menu a conversation's ⋮ button or a right click on it opens.
function menu(at, conversation) {
  const { id, title, archived, withheld, muted, pinned, character, tags } = conversation;
  // On one of several selected, it is about them all.
  if (selection.has(id) && selection.size > 1) return selectionMenu(at, selectedOnes());
  popup(at, [
    ["Rename", () => (renaming = id), false, "pencil"],
    ["Settings", () => conversationSettings(id), false, "settings"],
    ["Open in new window", () => inWindow(id), false, "lucide/app-window"],
    [selection.has(id) ? "Unselect" : "Select", () => select(id), false, "lucide/square-check"],
    null,
    [pinned ? "Unpin" : "Pin", () => invoke("pin_conversation", { id, pinned: !pinned }), false, pinned ? "lucide/pin-off" : "lucide/pin"],
    ["Folder", folderEntries([conversation]), false, "lucide/folder"],
    ["Tags…", () => tagsOfConversation({ id, title, tags }), false, "lucide/tag"],
    null,
    [
      "New conversation, same seats",
      () => leaving("A new conversation", () => invoke("new_like", { id })),
      false,
      "copy-plus",
    ],
    ["Export", formats((format) => invoke("export_conversation", { id, format })), false, "download"],
    ["Copy", formats((format) => copy(id, format)), false, "clipboard-copy"],
    null,
    [
      muted ? "Unmute" : "Mute",
      () => invoke("mute_conversation", { id, muted: !muted }),
      false,
      muted ? "lucide/bell" : "lucide/bell-off",
    ],
    [
      archived ? "Back to the list" : "Archive",
      () => invoke("archive_conversation", { id, archived: !archived }),
      false,
      archived ? "archive-arrow-up" : "archive",
    ],
    // A scenario is never open to other conversations.
    ...(character
      ? []
      : [[
          withheld ? "Let other conversations read it" : "Keep from other conversations",
          () => invoke("withhold_conversation", { id, withheld: !withheld }),
          false,
          withheld ? "lucide/eye" : "lucide/eye-off",
        ]]),
    ["Delete", () => deleting(id, title), true, "trash"],
  ]);
}

/// Open a conversation's settings. Another conversation is opened first, and its settings
/// once the engine has it on screen.
let settingsFor = null;
function conversationSettings(id) {
  if (id === view.current) return window.settingsOpen("conversation");
  leaving("Opening another conversation", () => {
    settingsFor = id;
    invoke("open_conversation", { id });
  });
}

/// Close the menu. True if it was open.
function unmenu() {
  menuLine = null;
  const box = $("menu");
  box?.remove();
  return !!box;
}

const switchSound = () => invoke("set_sound", { on: !view.sound_on });

/// The volumes set by the sliders and not yet saved, and the timer that saves them.
let unsavedVolumes = null;
let volumeTimer = 0;

/// The volumes, over the speaker button: heard as a slider moves, saved once it rests.
function volumeMenu() {
  const now = unsavedVolumes ?? [...view.volumes];
  const row = (label, which) => {
    const out = el("output", {}, `${now[which]}%`);
    const input = el("input", { type: "range", min: 0, max: 100, value: now[which], ariaLabel: `${label} volume` });
    input.oninput = () => {
      now[which] = Number(input.value);
      out.textContent = `${now[which]}%`;
      unsavedVolumes = now;
      const [voices, sounds] = now;
      invoke("set_volumes", { voices, sounds });
      clearTimeout(volumeTimer);
      volumeTimer = setTimeout(() => {
        unsavedVolumes = null;
        invoke("keep_volumes", { voices, sounds });
      }, 300);
    };
    return el("label", {}, label, el("div", { className: "slider" }, input, out));
  };
  const mute = view.sound_on
    ? ["Mute", switchSound, false, "volume-x", "", "Replies appear as text only. In a call the microphone is muted too."]
    : ["Unmute", switchSound, false, "volume-2"];
  const at = $("sound").getBoundingClientRect();
  popup({ clientX: at.left, clientY: at.top }, [mute]);
  const box = $("menu");
  box.classList.add("volumes");
  box.onclick = (e) => e.stopPropagation();
  box.prepend(...(pluginOn("voice") ? [row("Call", 0)] : []), row("App sounds", 1), make("hr", "rule"));
  // Its size is only known now.
  box.style.left = `${Math.max(4, Math.min(at.left, innerWidth - box.offsetWidth - 4))}px`;
  box.style.top = `${at.top - box.offsetHeight - 4}px`;
  fitMenu(box);
  box.querySelector("input").focus();
}

/// The conversations with a seat's message not yet seen. What was seen of each, by its
/// `changed`, is kept in `localStorage`, which the windows share: one read in any window is read
/// in all. The first time, everything counts as seen.
function unseen() {
  let marks = null;
  try {
    marks = JSON.parse(localStorage.getItem("seen"));
  } catch {}
  const first = !marks || typeof marks !== "object";
  const kept = {};
  const unread = new Set();
  for (const c of view.history) {
    const at = first ? undefined : marks[c.id];
    const looked = first || c.id === view.current || c.elsewhere || (at === undefined && !c.from_seat);
    // Never lowered, so two windows a tick apart do not undo each other.
    kept[c.id] = Math.max(at ?? 0, looked ? c.changed : 0);
    if (!looked && c.from_seat && c.changed > kept[c.id]) unread.add(c.id);
  }
  const now = JSON.stringify(kept);
  if (now !== localStorage.getItem("seen")) localStorage.setItem("seen", now);
  return unread;
}
let unread = new Set();
// Another window saw one.
addEventListener("storage", (e) => ["seen", "folded-folders", "pinned-folders", "pins-folded", "folded-dates", "arrange-conversation"].includes(e.key) && view && conversations());

/// The list as it stands: `rows`, all that is listed in order, for a search or filters, else
/// `folders` with whether each is folded and how many are in it, or `dates` with whether each is folded;
/// `pinned`, `loose`, `archived`, and `older`, how many are left out for their age, or would be.
function arrangedList() {
  if (finding || filtered()) return { rows: view.history.filter(shows) };
  const { group, age } = listing();
  const here = view.history.filter((c) => !c.archived);
  const pinned = here.filter((c) => c.pinned);
  const all = here.filter((c) => !c.pinned);
  // What is open, at work or not read yet is listed however old it is.
  const { shown, older } = recent(all, age, Date.now(), (c) => c.id === view.current || c.calling || c.working || c.elsewhere || unread.has(c.id));
  const kept = showOlder ? all : shown;
  const now = { pinned, folders: [], dates: [], loose: [], archived: view.history.filter((c) => c.archived), older: older.length };
  if (group === "date") {
    const folded = foldedDates();
    return { ...now, dates: dated(kept, Date.now()).map(([key, label, inside]) => [key, label, inside, folded.has(key)]) };
  }
  if (group === "none") return { ...now, loose: kept };
  const folded = foldedFolders();
  const listed = new Set(kept);
  // A folder stays though all in it are pinned: there is still something to drop on, and its menu.
  const { folders } = foldered(here);
  const { loose } = foldered(all);
  const left = ([name, held]) => {
    const inside = held.filter((c) => !c.pinned);
    return [name, inside.filter((c) => listed.has(c)), folded.has(name.toLowerCase()), inside.length];
  };
  return {
    ...now,
    folders: pinnedFirst(folders, pinnedFolders()).map(left),
    loose: loose.filter((c) => listed.has(c)),
  };
}
/// The ids of the conversations that can be seen in the list, from the top down.
function shownIds() {
  const { rows, pinned, folders, dates, loose, archived } = arrangedList();
  const open = ([, inside, shut]) => (shut ? [] : inside);
  return (rows ?? [...(pinsFolded() ? [] : pinned), ...folders.flatMap(open), ...dates.flatMap(([, ...date]) => open(date)), ...loose, ...(showArchived ? archived : [])]).map((c) => c.id);
}

function conversations() {
  unread = unseen();
  // Something changed in a conversation while a search is set: search again.
  const changed = JSON.stringify(view.history.map((c) => c.changed));
  if (finding && found && searchedAt !== changed) {
    // Noted now, so that drawing the list again does not put the search off.
    searchedAt = changed;
    clearTimeout(searchSoon);
    searchSoon = setTimeout(search, 200);
  }
  // A tag no conversation has any more is let go, or nothing would show and nothing be there to untick.
  const used = new Set(conversationTags().map((tag) => tag.toLowerCase()));
  for (const tag of [...filters.tags]) if (!used.has(tag)) filters.tags.delete(tag);
  const how = [listing(), [...foldedFolders()], [...pinnedFolders()], pinsFolded(), [...foldedDates()], showOlder, new Date().toDateString()];
  $("filter-conv").classList.toggle("on", !!filtered());
  onlyShown();
  const key = JSON.stringify([view.history, view.current, view.projects.length, view.character, view.dots, view.last, view.list_tags, how, renaming, showArchived, [...unread], finding, found && [...found], filters, [...filters.seats], [...filters.agents], [...filters.tags], [...selection]]);
  if (key === listed) return;
  // A title being typed is left alone: the list is drawn again once it is done.
  if (renaming !== null && document.querySelector(".naming")) return;
  // So is one being dragged.
  if (dragging) return;
  listed = key;
  drawSelection();
  const now = arrangedList();
  if (now.rows) {
    // Searching or filtering: one list of what passes, archived ones among them if asked for.
    const rows = now.rows.map(row);
    if (!rows.length) {
      const none = document.createElement("p");
      none.textContent = finding && !found ? "Searching…" : "No conversation matches.";
      rows.push(none);
    }
    $("kept").replaceChildren(...rows);
    const box = document.querySelector(".naming");
    if (box) {
      box.focus();
      box.select();
    } else renaming = null;
    return;
  }
  const { pinned, folders, dates, loose, archived, older } = now;
  const files = listing().group === "folder";
  const movable = (c) => {
    const one = row(c);
    one.dataset.id = c.id;
    // Only among folders is there anywhere to drop it.
    one.draggable = files && renaming !== c.id;
    return one;
  };
  const grouped = (heading, inside, shut) => {
    const group = make("div", `folder-group${shut ? "" : " open"}`, heading);
    if (!shut && inside.length) group.append(make("div", "inside", ...inside.map(movable)));
    return group;
  };
  const rows = [];
  if (pinned.length) {
    const shut = pinsFolded();
    const heading = foldRow("Pinned", pinned, shut, ["lucide/pin", "lucide/pin"], "the pinned ones", `${pinned.length}`, foldPins);
    const group = grouped(withMenu(heading, () => groupEntries("Pinned", pinned)), pinned, shut);
    group.dataset.pins = "";
    rows.push(group);
  }
  rows.push(
    ...folders.map(([name, inside, shut, all]) => {
      const group = grouped(folderRow(name, inside, shut, all), inside, shut);
      group.dataset.folder = name;
      return group;
    }),
  );
  const calendar = ["lucide/calendar", "lucide/calendar-days"];
  rows.push(
    ...dates.map(([key, label, inside, shut]) => {
      const heading = foldRow(label, inside, shut, calendar, "these", `${inside.length}`, (fold) => foldDate(key, fold));
      return grouped(withMenu(heading, () => groupEntries(label, inside)), inside, shut);
    }),
  );
  rows.push(...loose.map(movable));
  if (!rows.length && !older) {
    const none = document.createElement("p");
    none.textContent = "Conversations are kept here.";
    rows.push(none);
  }
  const fold = (label, act) => {
    const button = el("button", { className: "fold" }, label);
    button.onclick = (e) => {
      e.stopPropagation();
      act();
      conversations();
    };
    return button;
  };
  if (older) rows.push(fold(`${showOlder ? "▾ Hide" : "▸ Show"} older (${older})`, () => (showOlder = !showOlder)));
  if (archived.length) {
    rows.push(fold(`${showArchived ? "▾" : "▸"} Archived (${archived.length})`, () => (showArchived = !showArchived)));
    if (showArchived) rows.push(...archived.map(row));
  }
  $("kept").replaceChildren(...rows);
  const box = document.querySelector(".naming");
  if (box) {
    box.focus();
    box.select();
  } else renaming = null;
}

/// A seat by name, with its agent's icon in front, in its colour.
function seatName([name, colour, agent]) {
  const span = document.createElement("span");
  span.className = "named";
  // Somebody who has left the settings has no agent to draw the icon of.
  if (agent) {
    span.append(symbol(agent));
  }
  span.append(name);
  span.style.color = rgb(colour);
  return span;
}

/// Who is in the conversation on screen, across its top, and the button that opens its own
/// settings: who is in it, its instructions and each seat's voice and model.
let casted = "";
function cast() {
  const key = JSON.stringify([view.cast, view.titles, view.brief, view.connectors, view.projects, view.usage, view.plugins]);
  if (key === casted) return;
  casted = key;
  const label = document.createElement("small");
  label.textContent = view.cast.length ? "In this conversation" : "Nobody in this conversation";
  const open = document.createElement("button");
  open.id = "seats";
  const symbol = document.createElement("i");
  symbol.className = "icon";
  open.append(symbol);
  if (view.cast.length) {
    icon(symbol, "settings");
    open.append("Conversation");
    open.title = "Who is in this conversation, its instructions, and each seat's settings";
    open.onclick = () => window.settingsOpen("conversation");
  } else {
    icon(symbol, "plus");
    open.append("Add someone");
    open.className = "first";
    open.title = "Add a seat to this conversation";
    open.onclick = () => window.settingsOpen("conversation");
  }
  const titles = new Map(view.titles);
  const held = new Map(view.usage?.held);
  const seats = view.cast.map((seat) => {
    const name = opens(seatName(seat), seat[0]);
    const now = held.get(seat[0]);
    if (now) {
      name.append(fullness(now));
      name.title = `${heldOf(now)}\n${name.title}`;
    }
    if (titles.has(seat[0])) name.title = `${titles.get(seat[0])}\n${name.title}`;
    return name;
  });
  const work = window.work?.buttons?.() ?? [];
  $("cast").replaceChildren(label, ...seats, ...plugs(), ...projects(), ...spent(), open, $("call"), ...(window.boardButtons?.() ?? []), ...work);
}

/// The connectors somebody in the conversation uses, as one small button that opens their
/// switches. Nothing while there are none.
function plugs() {
  const used = view.connectors
    .map((plug) => [plug.name, plug.on ? plug.seats.filter(([, uses]) => uses).map(([name]) => name) : []])
    .filter(([, seats]) => seats.length);
  if (!used.length) return [];
  const button = document.createElement("button");
  button.id = "plugs";
  button.append(symbol("plug"), used.map(([name]) => name).join(", "));
  button.title = `Connectors on in this conversation · ${used.map(([name, seats]) => `${name}: ${seats.join(", ")}`).join(" · ")}`;
  button.onclick = () => window.settingsOpen("conversation:connectors");
  return [button];
}

/// The projects the seats may read, as one small button that shows or hides their files.
/// Nothing while there are none.
function projects() {
  if (!view.projects.length) return [];
  const button = document.createElement("button");
  button.id = "projects";
  button.append(symbol("folder-code"), view.projects.map((p) => p.name).join(", "));
  const files = pluginOn("workspace");
  const named = view.projects.map((p) => `${p.name} (${p.path})`).join(", ");
  button.title = files ? `Show or hide the files of ${named} · Ctrl+B` : `The seats may read ${named}`;
  button.onclick = () => (files ? window.work.toggle() : window.settingsOpen("conversation:projects"));
  return [button];
}

/// The instructions for the conversation on screen, under who is in it while they are set.
/// Their heading folds them away, in every conversation until it is clicked again; a click on the
/// text opens them in the conversation's settings.
let briefed = null;
function brief() {
  if (briefed === view.brief) return;
  briefed = view.brief;
  const box = $("brief");
  box.hidden = !view.brief;
  if (!view.brief) return box.replaceChildren();
  const text = el("div", { className: "said", title: "Click to change" }, view.brief);
  text.onclick = () => window.settingsOpen("conversation:brief");
  const mark = symbol("chevron-down");
  const fold = el("button", { className: "fold" }, mark, "Instructions for everyone");
  const shape = () => {
    const folded = localStorage.getItem("brief-folded") === "1";
    text.hidden = folded;
    icon(mark, folded ? "chevron-right" : "chevron-down");
    fold.title = folded ? "Show the instructions" : "Hide the instructions";
    fold.ariaExpanded = String(!folded);
  };
  fold.onclick = () => {
    localStorage.setItem("brief-folded", text.hidden ? "0" : "1");
    shape();
  };
  shape();
  box.replaceChildren(fold, text);
}

document.addEventListener("click", unmenu);
$("empty-settings").onclick = () => window.settingsOpen("conversation");
$("new").onclick = () => leaving("A new conversation", () => invoke("new_conversation"));
$("new-window").onclick = () => invoke("open_window", { id: null });

// Scenarios: the masks button lists the app's own; one picked, or a folder imported, is read and
// the page asks which agent plays whom and which modifiers to add. The opening goes into the box.
$("scenario").onclick = async () => {
  let list;
  try {
    list = await invoke("scenarios");
  } catch (e) {
    return scenarioBox(null, `${e}`);
  }
  scenarioPicker(list);
};

/// Start scenario `id`: ask who plays whom. `back` returns to the list it was picked from, if any.
window.scenarioStart = async (id, back) => {
  try {
    scenarioBox(await invoke("scenario_open", { id }), "", back);
  } catch (e) {
    scenarioBox(null, `Not started: ${e}`, back);
  }
};

/// The app's scenarios to start one from, with a folder to import and the way to manage them.
function scenarioPicker(list) {
  const panel = el("section", { className: "scenario picking" });
  panel.append(el("h3", {}, "Start a scenario"));
  if (!list.length) panel.append(el("p", { className: "weak" }, "No scenarios yet: import a folder, or make one in Settings, Scenarios."));
  const items = el("div", { className: "scenes" });
  const card = (scene) => {
    const { id, title, summary, characters, tags = [] } = scene;
    const pick = el("button", { className: "plain" });
    const top = el("span", { className: "top" });
    top.append(el("span", {}, title), el("span", { className: "weak" }, plural(characters, "character")));
    pick.append(top);
    if (summary) pick.append(el("span", { className: "summary weak" }, summary));
    if (tags.length) pick.append(tagBadges(tags));
    pick.title = `Start ${title}`;
    pick.onclick = () => {
      // Back shows this same list again, as it was searched, narrowed and scrolled.
      const top = items.scrollTop;
      window.scenarioStart(id, () => {
        overlay(panel);
        items.scrollTop = top;
        pick.focus({ preventScroll: true });
      });
    };
    return pick;
  };
  // A search box and the tags to narrow the list by: a card shows when it has every tag picked
  // and every word typed. With a tag picked they are not grouped by tag.
  const picked = new Set();
  const none = el("p", { className: "weak" }, "No scenario matches.");
  none.hidden = true;
  const find = el("input", { className: "find" });
  Object.assign(find, { type: "search", placeholder: "Search scenarios", spellcheck: false });
  const narrow = () => {
    const shown = list.filter((scene) => hasTags(scene, picked) && matches(scene, find.value));
    const how = arrangement("scenario");
    const groups = arranged(shown, picked.size ? { ...how, group: "none" } : how, (scene) => scene.title);
    // The box keeps the height it opened with, or it would move under the open Tags menu.
    if (items.isConnected && !items.style.height) items.style.height = `${items.offsetHeight}px`;
    items.replaceChildren(
      ...groups.flatMap(([heading, scenes]) => [...groupHeading(heading, scenes), ...scenes.map(card)]),
    );
    none.hidden = shown.length > 0;
  };
  narrow();
  find.oninput = narrow;
  find.onkeydown = (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    items.querySelector("button")?.click();
  };
  const chips = el("div", { className: "tags" });
  chips.append(tagFilter(list, picked, narrow) ?? "", arrangeMenus("scenario", list, narrow));
  if (list.length > 1) panel.append(find);
  if (chips.childElementCount) panel.append(chips);
  if (list.length) panel.append(none, items);
  const take = el("button", {}, "Import a folder…");
  take.title = "Copy a scenario's folder among yours and start it";
  take.onclick = async () => {
    try {
      const id = await invoke("scenario_import");
      // The list has one more now, so Back reads it again.
      if (id) window.scenarioStart(id, $("scenario").onclick);
    } catch (e) {
      scenarioBox(null, `Not imported: ${e}`, $("scenario").onclick);
    }
  };
  const manage = el("button", {}, "Manage…");
  manage.title = "Make and change scenarios in Settings";
  manage.onclick = () => {
    unask();
    window.settingsOpen("scenarios");
  };
  const close = el("button", {}, "Close");
  close.onclick = unask;
  const buttons = el("div", { className: "buttons" });
  buttons.append(take, manage, close);
  panel.append(buttons);
  overlay(panel);
  (list.length > 1 ? find : items.querySelector("button") ?? take).focus();
}

/// Who plays a character when the user does: no agent's name, since none is empty.
const ME = "";

/// Ask what each character of a scenario is called and who plays it, then start it. With `back`, a
/// button returns to the list of scenarios.
function scenarioBox(peek, failed, back) {
  const panel = el("section", { className: "scenario" });
  const buttons = el("div", { className: "buttons" });
  const close = el("button", {}, peek ? "Cancel" : "Close");
  close.onclick = unask;
  const goBack = back ? [el("button", { className: "plain back", title: "Back to the list of scenarios" }, symbol("lucide/arrow-left"), "Back")] : [];
  for (const button of goBack) button.onclick = () => back();
  if (!peek) {
    buttons.append(...goBack, close);
    panel.append(el("p", {}, failed), buttons);
  } else {
    const agents = (view?.templates ?? []).map(([name]) => name);
    const players = [[ME, "Me", "lucide/user"], ...(view?.templates ?? []).map(([name, colour, face]) => [name, name, face, colour])];
    const head = el("div", { className: "head" });
    head.append(...goBack, el("h3", {}, peek.title || "Scenario"));
    panel.append(head);
    if (peek.summary) panel.append(el("p", { className: "summary weak" }, peek.summary));
    panel.classList.add("casting");
    const roles = peek.characters.some(([, , both]) => both.some(Boolean));
    const rows = el("div", { className: "cast" });
    panel.append(rows);
    // The scenario's characters by place, then those added here, which are this conversation's alone.
    const picks = [];
    const present = () => picks.filter((one) => !one.gone);
    const addRow = ([name, about, both], i, added = false) => {
      // One with a real name, such as a prisoner, is known to the others by its name here: a number.
      const real = peek.real[i] ?? "";
      const who = real || name || "the new character";
      const row = el("div", { className: "row" });
      row.title = about ? `${about}\n\nWhat ${who} is called, and who plays them.` : `What ${who} is called, and who plays them.`;
      const called = el("input", { type: "text", value: name, placeholder: name || "Name", maxLength: 24, spellcheck: false, ariaLabel: real ? `What the others call ${who}` : `Name of ${who}` });
      const known = real && el("input", { type: "text", value: real, placeholder: real, maxLength: 24, spellcheck: false, ariaLabel: `Real name of ${who}`, title: "The real name: only this character is told it" });
      // A name typed is kept when the gender changes; one the dice or the scenario gave is not.
      const one = { name, real, typed: false, added, gone: false };
      const person = known || called;
      called.oninput = ready;
      person.oninput = () => ((one.typed = !!person.value.trim()), ready());
      // The scenario's own pick while there is such an agent, else the next in order.
      const own = peek.players[i];
      const agent = (agents.includes(own) ? own : agents[i % agents.length]) ?? ME;
      // The user plays one character at most: picking another gives the first back to its agent.
      const pick = picker(players, agent, `Who plays ${who}`, () => {
        if (pick.value === ME) for (const other of present()) if (other.pick !== pick && other.pick.value === ME) other.pick.value = other.agent;
        ready();
      });
      const roll = squareButton("dices", added ? "A name at random" : `Another name for ${who}, at random`, () => {
        rename(one);
        ready();
      });
      const numbered = !!real && /^\d{1,6}$/.test(name);
      const redraw = squareButton("dices", `Another number for ${who}, at random`, () => {
        renumber(one);
        ready();
      });
      if (real) {
        called.classList.add("number");
        called.title = "What the others call them, and how you speak to them";
      }
      const naming = real ? [known, roll, el("span", { className: "weak" }, numbered ? "No." : "as"), called, ...(numbered ? [redraw] : [])] : [called, roll];
      const was = peek.genders[i] ?? "";
      const gender = picker(GENDERS, was, `Whether ${who} is a woman or a man: ${added ? "the name and the voice follow" : "the name, the voice and the scenario's words follow"}`, () => regender(one));
      gender.button.classList.add("gender");
      const role = el("span", { className: "role weak" });
      const controls = [...naming, gender.button, pick.button];
      const out = squareButton("x", added ? "Remove this character" : `Leave ${who} out of this conversation`, () => {
        if (added) {
          picks.splice(picks.indexOf(one), 1);
          row.remove();
          one.more.remove();
          more.focus();
          return ready();
        }
        one.gone = !one.gone;
        // One left out is nobody's: the user may play another.
        if (one.gone && pick.value === ME) pick.value = agent;
        row.classList.toggle("gone", one.gone);
        for (const control of controls) control.disabled = one.gone;
        out.replaceChildren(symbol(one.gone ? "plus" : "x"));
        out.title = one.gone ? `Put ${who} back` : `Leave ${who} out of this conversation`;
        ready();
      });
      row.append(...naming, gender.button, ...(roles ? [role] : []), pick.button, out);
      rows.append(row);
      if (added) {
        one.text = el("textarea", { rows: 3, maxLength: 4000, placeholder: "Who they are and what they want. Only this character is told this.", ariaLabel: "Instructions of the new character" });
        one.known = el("input", { type: "text", maxLength: 200, placeholder: "What everyone knows about them, such as: the station's cook", ariaLabel: "What everyone knows about the new character", title: "Everyone is told that this character is there, and this about them" });
        one.more = el("div", { className: "newcomer" });
        const told = el("div", { className: "row" });
        told.append(one.known);
        if (peek.groups.length) {
          one.group = picker([["", "No group"], ...peek.groups.map((name) => [name, name])], "", "Which group the new character is in", () => {});
          told.append(one.group.button);
        }
        one.more.append(told, one.text);
        rows.append(one.more);
      }
      picks.push(Object.assign(one, { called, person, numbered, pick, agent, gender, was, role, both }));
      return one;
    };
    const more = el("button", { className: "shuffle", title: "Add a character to this conversation. The scenario is not changed." }, symbol("plus"), "Add a character");
    more.onclick = () => {
      const one = addRow(["", "", ["", ""]], picks.length, true);
      regender(one);
      ready();
      one.text.scrollIntoView({ block: "nearest" });
      one.called.focus();
    };
    panel.append(more);
    // Another name for a character, by the dice.
    const rename = (one) => {
      one.person.value = anyName(one.real || one.name, one.gender.value);
      one.typed = false;
    };
    const renumber = (one) => (one.called.value = anyName(one.name, ""));
    // What follows a character's gender here: its role, and its name unless that fits or was typed.
    const regender = (one) => {
      const gender = one.gender.value;
      if (gender === one.now) return;
      one.now = gender;
      const role = one.both[gender === "man" ? 1 : 0];
      one.role.textContent = one.role.title = role;
      const named = (list) => list.some((name) => plainOf(name) === plainOf(personOf(one)));
      const [women, men] = peek.names;
      const fits = !gender || /^\d+$/.test(personOf(one)) || named(gender === "man" ? men : women);
      if (!one.typed && gender === one.was) one.person.value = one.real || one.name;
      else if (!one.typed && !fits) rename(one);
      ready();
    };
    // One of the app's names that nobody here has; a character called by a number gets a number as long.
    const anyName = (name, gender) => {
      const taken = [...picks.flatMap(namesOf), ...peek.characters.map(([name]) => name), ...peek.real, view?.me?.[0]].map(plainOf);
      const digits = /^\d{1,6}$/.test(name) ? name.length : 0;
      const free = digits ? [] : (gender ? peek.names[gender === "man" ? 1 : 0] : peek.names.flat()).filter((one) => !taken.includes(plainOf(one)));
      for (let tries = 0; tries < 200; tries++) {
        const least = digits > 1 ? 10 ** (digits - 1) : 1;
        const one = digits ? `${least + Math.floor(Math.random() * (10 ** digits - least))}` : free[Math.floor(Math.random() * free.length)];
        if (one && !taken.includes(plainOf(one))) return one;
      }
      return name;
    };
    const clash = el("p", { className: "weak" });
    clash.setAttribute("role", "status");
    panel.append(clash);
    const nameOf = ({ called, name }) => called.value.trim() || name;
    const personOf = ({ person, real, name }) => person.value.trim() || real || name;
    const namesOf = (one) => (one.real ? [nameOf(one), personOf(one)] : [nameOf(one)]);
    // Two names are the same to the app when their letters and digits are.
    const ready = () => {
      const all = picks.flatMap((one) => namesOf(one).map((name) => ({ one, name, tag: plainOf(name) })));
      const twice = all.find(({ tag }, i) => tag && all.findIndex((other) => other.tag === tag) !== i);
      const seats = present().filter(({ pick }) => pick.value !== ME).length;
      const wrong = () => {
        if (picks.some((one) => one.added && !plainOf(nameOf(one)))) return "The character you added needs a name.";
        if (twice) {
          const { name, tag } = twice;
          const out = all.some((other) => other.one.gone && other.tag === tag);
          return out ? `${name} is left out, but the scenario's texts still use the name: pick another.` : `Two characters are called ${name}.`;
        }
        if (!seats) return "Somebody else has to play too.";
        if (seats > peek.seats) return `A conversation holds ${plural(peek.seats, "seat")} and this takes ${seats}: leave somebody out, or allow more in Settings.`;
        return "";
      };
      clash.textContent = agents.length ? wrong() : "";
      clash.hidden = !clash.textContent;
      go.disabled = !agents.length || !!clash.textContent;
    };
    const actions = el("input", { type: "checkbox", checked: peek.actions });
    const acts = el("label", { className: "tick" }, actions, el("span", {}, "Actions"));
    acts.title = "Characters may show what they do between asterisks. You see it in italics; the voice leaves it out.";
    panel.append(acts);
    const ticks = peek.modifiers.map(([name, about]) => {
      const row = el("label", { className: "tick" });
      row.title = about || name;
      const tick = document.createElement("input");
      tick.type = "checkbox";
      row.append(tick, el("span", {}, name));
      return [row, tick];
    });
    if (ticks.length) {
      const note = el("p", { className: "weak" }, "Add to everyone's instructions");
      note.title = "Ticked rules are added to the instructions every seat is given.";
      panel.append(note);
      ticks.forEach(([row]) => panel.append(row));
    }
    if (!agents.length) panel.append(el("p", { className: "weak" }, "No agents to play them: turn one on in Settings, Agents."));
    const go = el("button", {}, "Start");
    peek.characters.forEach((character, i) => addRow(character, i));
    picks.forEach(regender);
    // A number is given anew each time.
    const renumbered = () => present().filter((one) => one.numbered).forEach(renumber);
    renumbered();
    ready();
    go.onclick = () =>
      leaving("A new conversation", async () => {
        unask();
        const modifiers = ticks.flatMap(([, tick], i) => (tick.checked ? [i] : []));
        const mine = picks.findIndex(({ pick }) => pick.value === ME);
        const started = await invoke("scenario_take", {
          cast: picks.map((one) => [nameOf(one), one.gender.value, one.pick.value, one.real ? personOf(one) : ""]),
          plays: mine < 0 ? null : mine,
          gone: picks.flatMap((one, i) => (one.gone ? [i] : [])),
          added: picks.filter((one) => one.added).map((one) => ({ text: one.text.value, known: one.known.value, groups: one.group?.value ? [one.group.value] : [] })),
          modifiers,
          actions: actions.checked,
        });
        if (!started?.opening) return;
        // The page may not show the new conversation yet: its opening then waits for it.
        const draft = { text: started.opening, to: [] };
        if (!drafts.shown(started)) return drafts.file(started, draft);
        fill(draft);
        addressing();
        $("typed").focus();
      });
    const shuffle = el("button", { className: "shuffle", title: "Give every character another name, at random" }, symbol("dices"), "Random names");
    shuffle.onclick = () => {
      present().forEach(rename);
      renumbered();
      ready();
    };
    const mix = el("button", { className: "shuffle", title: "Make every character a woman or a man, at random" }, symbol("dices"), "Random genders");
    mix.onclick = () => {
      for (const one of present()) {
        one.gender.value = Math.random() < 0.5 ? "woman" : "man";
        regender(one);
      }
    };
    buttons.append(el("div", { className: "dice" }, shuffle, mix), go, close);
    panel.append(buttons);
  }
  overlay(panel);
  close.focus();
}

// The list of conversations: folded to a strip of buttons, or as wide as it was dragged.
// Both are kept in the page's own storage.
const LIST_WIDTH = [170, 0.45]; // the least, and the most as a part of the window's, as in style.css
const FOLD_BELOW = 110; // dragged narrower than this, the list folds
function listShape() {
  const folded = localStorage.getItem("list-folded") === "1";
  $("history").classList.toggle("folded", folded);
  const width = Number(localStorage.getItem("list-width")) || 230;
  $("history").style.width = folded ? "" : `${width}px`;
  const fold = $("fold");
  icon(fold.querySelector(".icon"), folded ? "panel-left-open" : "panel-left-close");
  fold.title = folded ? "Show the conversations" : "Hide the conversations";
  // The workspace has what the list leaves.
  window.work?.place?.();
}
$("fold").onclick = () => {
  localStorage.setItem("list-folded", $("history").classList.contains("folded") ? "0" : "1");
  listShape();
};
dragged($("grip"), () => {
  const left = $("history").getBoundingClientRect().left;
  const was = localStorage.getItem("list-width");
  return (m) => {
    const want = m.clientX - left;
    const fold = want < FOLD_BELOW;
    if (fold) {
      // Folded, it opens again as wide as it was before the drag, and the drag is over.
      if (was) localStorage.setItem("list-width", was);
      else localStorage.removeItem("list-width");
      localStorage.setItem("list-folded", "1");
    } else {
      localStorage.setItem("list-width", Math.round(Math.min(Math.max(want, LIST_WIDTH[0]), innerWidth * LIST_WIDTH[1])));
    }
    listShape();
    return !fold;
  };
});
$("grip").ondblclick = () => {
  localStorage.removeItem("list-width");
  listShape();
};
listShape();

// The activity bars: a row as wide as the window, lit from the middle outwards. The engine
// sends how far to reach (0 to 1); the wobble is made here.
const PITCH = 6; // a bar and its gap, as in style.css
const CORE = 2; // bars each side of the middle that are lit by any activity at all
let bars = [];
let level = { tone: "idle", moving: false, height: 0 };

function fit() {
  const count = Math.max(5, (Math.floor($("bars").clientWidth / PITCH) - 1) | 1);
  if (count === bars.length) return;
  bars = Array.from({ length: count }, () => document.createElement("i"));
  $("bars").replaceChildren(...bars);
  moveBars();
}
new ResizeObserver(fit).observe($("bars"));

function tone(t) {
  if (typeof t === "object") return rgb(t.seat);
  return { voice: "var(--voice)", muted: "var(--muted)", idle: "var(--weak)" }[t];
}

// The bars are drawn once for each `level`, and frame after frame only while they move.
let barsMoving = false;
function moveBars() {
  if (barsMoving) return;
  barsMoving = true;
  requestAnimationFrame(animate);
}
/// Whether the settings or Windows ask for no motion: the bars then stand still at their height.
const still = () => document.documentElement.dataset.motion === "reduce" || matchMedia("(prefers-reduced-motion: reduce)").matches;

function animate(now) {
  barsMoving = false;
  const time = now / 1000;
  const wobbles = level.moving && !still();
  const mid = (bars.length - 1) / 2;
  const reach = Math.min(Math.max(level.height, 0), 1);
  const edge = reach > 0 ? Math.max(reach * mid, CORE) : -1;
  const strength = Math.min(0.35 + reach, 1);
  bars.forEach((bar, i) => {
    const away = Math.abs(i - mid);
    const lit = away <= edge;
    const wobble = wobbles ? 0.6 + 0.4 * Math.sin(time * 9 + i * 1.7) * Math.cos(time * 4 - i * 0.6) : 1;
    const tall = lit ? 4 + 20 * strength * (1 - 0.75 * (away / edge)) * wobble : 3;
    bar.classList.toggle("lit", lit);
    bar.style.height = `${tall}px`;
  });
  $("bars").style.setProperty("--spread", `${Math.max(reach * 115, 4)}%`);
  $("bars").style.setProperty("--glow", edge < 0 ? 0 : 0.3 + 0.7 * reach);
  if (wobbles) moveBars();
}

// Doing something that would stop a reply in progress asks first. `what` names the doing,
// as in "A new conversation".
function interrupting(what, run) {
  if (!view?.busy) return run();
  ask(`${view.holder ?? "A model"} is still answering. ${what} stops that.`, [["Stop it", run, true], ["Keep going"]]);
}

window.interrupting = interrupting;

/// Leaving the conversation on screen closes the files open in its editor: changes there that
/// are not saved are asked about first, then a reply in progress.
/// Leaving a conversation asks about unsaved files only: what goes on in it carries on.
function leaving(what, run) {
  if (!window.work?.unsaved?.(what, run)) run();
}
window.leaving = leaving;

// Who the message box writes to: everyone, aloud (none named), or some seats alone, by name,
// each sent a copy of its own. It stays on them until changed, so nothing meant for one is sent to all.
let dm = [];

/// Put a conversation's draft in the message box, for those it was meant for.
function fill({ text, to }) {
  $("typed").value = text;
  undo.start($("typed"));
  dm = to;
}
const ALOUD = $("typed").placeholder;

/// Names in a sentence: "A", "A and B", "A, B and C".
const sentence = (names) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`);

function addressing() {
  dm = dm.filter((who) => view.cast.some(([name]) => name === who));
  const some = dm.length > 0;
  const who = sentence(dm);
  $("typing").classList.toggle("private", some);
  // Writing to one seat alone: the box takes that seat's colour. To several, the accent.
  const seat = dm.length === 1 && view.cast.find(([name]) => name === dm[0]);
  if (seat) $("typing").style.setProperty("--dm", rgb(seat[1]));
  else $("typing").style.removeProperty("--dm");
  $("to").querySelector("span").textContent = some ? dm.join(", ") : "Everyone";
  icon($("to").querySelector(".icon"), some ? "lock" : "users");
  // Long names are cut short on the button: the tooltip has them whole.
  $("to").title = some ? `Only ${who} · who this message is for` : "Who this message is for";
  $("to").hidden = !view.cast.length;
  $("tell").hidden = !some;
  $("tell").title = some ? `Only ${who} ${dm.length > 1 ? "see" : "sees"} it, not asked to answer · Ctrl+Enter` : "";
  $("send").title = !some
    ? "Send · Enter"
    : dm.length > 1
      ? `Ask ${who}, each alone: each answers you privately · Enter`
      : `Ask ${who} alone: answers you privately · Enter`;
  $("send").ariaLabel = some ? "Ask" : "Send";
  // Nobody to answer: nothing can be sent until someone is added.
  const empty = !view.cast.length;
  $("typed").disabled = empty;
  $("snippets").disabled = empty;
  $("attach").disabled = empty;
  $("typed").placeholder = empty
    ? "Add someone to this conversation to start"
    : dm.length
      ? `Private message to ${sentence(dm)} · Enter asks for an answer, Ctrl+Enter only tells`
      : pluginOn("voice")
        ? ALOUD
        : ALOUD.replace("Type instead of talking", "Type a message");
  sendable();
}

/// Write to one seat alone, or with `null` to everyone.
function choose(name) {
  dm = name ? [name] : [];
  addressing();
  $("typed").focus();
}

/// Write to each seat of a group alone.
function chooseGroup(names) {
  dm = [...names];
  addressing();
  $("typed").focus();
}

/// Whether these seats, and no others, are written to.
const writingTo = (names) => dm.length === names.length && names.every((name) => dm.includes(name));

/// Ctrl+click in the To menu: add a seat to those written to, or take it off.
function toggleDm(name) {
  dm = dm.includes(name) ? dm.filter((who) => who !== name) : [...dm, name];
  addressing();
}

// A click picks one seat; Ctrl+click picks several and keeps the menu open, drawn again where it was.
function toMenu(at) {
  popup(at, [
    ["Everyone, aloud", () => choose(null), false, "users"],
    ...view.cast.map(([name, colour, agent]) => [
      `${dm.includes(name) ? "✓" : "🔒"} ${name} alone`,
      (e) => {
        if (!e?.ctrlKey) return choose(name);
        toggleDm(name);
        toMenu(at);
      },
      false,
      agent,
      rgb(colour),
    ]),
    ...(view.groups.length ? [null] : []),
    ...view.groups.map(([name, names]) => [
      `${writingTo(names) ? "✓" : "🔒"} ${name}: ${sentence(names)}, each alone`,
      () => chooseGroup(names),
      false,
      "users",
    ]),
    ...(view.cast.length > 1 ? [null, "Ctrl+click to pick several"] : []),
  ]);
}

$("to").onclick = (e) => {
  e.stopPropagation();
  toMenu({ clientX: e.clientX, clientY: e.clientY });
};

/// Send what was typed: aloud, or to some seats alone, each asked to answer if `answer`. A
/// command (`command.rs`) may be refused: then it goes back in the box of its conversation.
function send(answer) {
  const typed = $("typed");
  if (typed.disabled || (!typed.value.trim() && !view?.attached.length)) return;
  const text = typed.value;
  const [from, to] = [{ current: view.current, key: view.key }, dm];
  const sent = dm.length ? invoke("tell", { names: dm, text, answer }) : invoke("say", { text, answer });
  sent.catch((e) => {
    toast(e);
    if (!drafts.shown(from)) return drafts.filed(from) || drafts.file(from, { text, to });
    if (typed.value) return;
    typed.value = text;
    sendable();
  });
  typed.value = "";
  undo.start(typed);
  sendable();
  typed.focus();
}

// Snippets: messages kept under a name in the settings. Picking one puts it in the box, after
// what is there, to be changed and sent.
$("snippets").onclick = async (e) => {
  e.stopPropagation();
  const kept = await invoke("snippets");
  const put = (text) => {
    const typed = $("typed");
    const now = typed.value.trimEnd();
    typed.value = now ? `${now}\n${text.trim()}` : text.trim();
    sendable();
    typed.focus();
    typed.setSelectionRange(typed.value.length, typed.value.length);
  };
  const usable = sorted("snippet", kept.filter((snippet) => snippet.text.trim()), keptName);
  const entry = (snippet) => [keptName(snippet), () => put(snippet.text), false, null, null, snippet.text];
  const manage = ["Snippets…", () => window.settingsOpen("snippets"), false, "settings"];
  if (!usable.length) return popup(e, [manage]);
  // Those with no tag first, then a submenu per tag; typing searches them all.
  const { loose, groups } = tagged(usable);
  const list = [...loose.map(entry), ...groups.map(([tag, items]) => [tag, items.map(entry), false, "lucide/tag"])];
  const search = (typed) => {
    const found = usable.filter((snippet) => matches(snippet, typed)).map(entry);
    return [...(found.length ? found : ["No match"]), null, manage];
  };
  popup(e, [...list, null, manage], search);
};

/// Send is dimmed while there is nothing to send, or nobody to send it to.
function sendable() {
  $("send").disabled = $("typed").disabled || (!$("typed").value.trim() && !view?.attached.length);
  shade();
}

// The message box's text is see-through: the same text is drawn behind it, with each @tag of
// someone in the conversation in their colour and the markdown a message accepts set off. Same
// font and width for every glyph, so the caret stays in place: no bold or italic face.
function shade() {
  const typed = $("typed");
  const back = $("shade");
  const command = /^\/([a-z]+)(?=\s|$)/i.exec(typed.value);
  const known = command && COMMANDS.some(([name]) => name === command[1].toLowerCase());
  const at = known ? command[0].length : 0;
  back.replaceChildren(
    ...(known ? [span("command", command[0])] : []),
    ...inline(typed.value.slice(at), new Map(view?.tags ?? [])),
    // A last empty line still takes its height.
    document.createTextNode("\u200b"),
  );
  grow();
  // Not under the box's scrollbar, so the lines wrap alike.
  back.style.right = `${typed.offsetWidth - typed.clientWidth}px`;
  back.scrollTop = typed.scrollTop;
}

/// The message box is as tall as its text, or as it was dragged to, up to half the window; the
/// transcript keeps its end in view.
function grow() {
  const typed = $("typed");
  const transcript = $("transcript");
  const atBottom = transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 40;
  typed.style.height = "auto";
  const fits = typed.scrollHeight + typed.offsetHeight - typed.clientHeight;
  typed.style.height = `${Math.max(fits, Number(localStorage.getItem("typed-height")) || 0)}px`;
  if (atBottom) transcript.scrollTop = transcript.scrollHeight;
}
dragged($("typed-grip"), (e) => {
  e.preventDefault();
  const bottom = $("typed").getBoundingClientRect().bottom;
  return (m) => {
    localStorage.setItem("typed-height", Math.round(Math.min(Math.max(bottom - m.clientY, 0), innerHeight / 2)));
    shade();
  };
});
$("typed-grip").ondblclick = () => {
  localStorage.removeItem("typed-height");
  shade();
};

// Inline markdown as `markdown()` reads it: code, bold, strike, italic; and @tags.
const INLINE = new RegExp(
  [
    /(`+)([^`\n]+?)\1/,
    /(\*\*|__)(?=\S)([^\n]+?)(?<=\S)\3/,
    /(~~)(?=\S)([^\n]+?)(?<=\S)\5/,
    /(\*)(?=[^\s*])([^*\n]+?)(?<=\S)\*/,
    /(?<![\p{L}\p{N}_])(_)(?=\S)([^_\n]+?)(?<=\S)_(?![\p{L}\p{N}_])/,
    /@([\p{L}\p{N}]+)/,
  ]
    .map((r) => r.source)
    .join("|"),
  "gu",
);
// A heading, list or quote mark at the start of a line.
const LEAD = /^( {0,3}(?:#{1,6}|[-*+]|\d+[.)]|>)(?= ))/gm;

/// The nodes `shade` draws for `text`: the marks dimmed, what they hold styled.
function inline(text, tags) {
  const out = [];
  const plain = (part) => {
    let at = 0;
    for (const m of part.matchAll(LEAD)) {
      if (m.index > at) out.push(document.createTextNode(part.slice(at, m.index)));
      out.push(span("mark", m[0]));
      at = m.index + m[0].length;
    }
    if (at < part.length) out.push(document.createTextNode(part.slice(at)));
  };
  let at = 0;
  for (const m of text.matchAll(INLINE)) {
    plain(text.slice(at, m.index));
    at = m.index + m[0].length;
    const [mark, inner, kind] =
      m[1] !== undefined ? [m[1], m[2], "code"]
      : m[3] !== undefined ? [m[3], m[4], "bold"]
      : m[5] !== undefined ? [m[5], m[6], "strike"]
      : m[7] !== undefined ? [m[7], m[8], "italic"]
      : m[9] !== undefined ? [m[9], m[10], "italic"]
      : [null, m[11], "tag"];
    if (kind === "tag") {
      const colour = tags.get(inner.toLowerCase());
      const group = tags.has(inner.toLowerCase()) && !colour;
      const el = span(colour ? "" : group ? "group" : null, m[0]);
      if (colour) el.style.color = rgb(colour);
      out.push(el);
      continue;
    }
    const held = span(kind);
    if (kind === "code") held.textContent = inner;
    else held.append(...inline(inner, tags));
    out.push(span("mark", mark), held, span("mark", mark));
  }
  plain(text.slice(at));
  return out;
}

function span(kind, text) {
  if (kind === null) return document.createTextNode(text);
  const el = document.createElement("span");
  if (kind) el.className = kind;
  if (text !== undefined) el.textContent = text;
  return el;
}
/// Typed smileys and the emoji they become once a space follows.
const SMILEYS = {
  ":)": "🙂", ":-)": "🙂", ":(": "🙁", ":-(": "🙁", ":D": "😄", ":-D": "😄", ";)": "😉", ";-)": "😉",
  ":P": "😛", ":p": "😛", ":O": "😮", ":o": "😮", ":'(": "😢", ":|": "😐", ":/": "😕", "B)": "😎",
  ":*": "😘", xD: "😆", XD: "😆", "<3": "❤️",
};
const SMILEY = new RegExp(
  `(?:^|\\s)(${Object.keys(SMILEYS).map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")}) $`,
);

/// A smiley at the start or after a space becomes its emoji when a space is typed after it.
function emoji(e) {
  if (e.inputType !== "insertText" || e.data !== " ") return;
  const typed = $("typed");
  const end = typed.selectionStart;
  const found = SMILEY.exec(typed.value.slice(0, end));
  if (!found) return;
  const from = end - 1 - found[1].length;
  typed.setRangeText(SMILEYS[found[1]], from, end - 1, "preserve");
  typed.selectionStart = typed.selectionEnd = from + SMILEYS[found[1]].length + 1;
}

$("typed").addEventListener("scroll", () => ($("shade").scrollTop = $("typed").scrollTop));
addEventListener("resize", shade);
$("typed").addEventListener("input", emoji);
$("typed").addEventListener("input", sendable);

$("call").onclick = () => invoke(view?.live && !view.call_place ? "end_call" : "start_call");
$("mic").onclick = () => invoke("set_mic", { on: !view.mic_on });
$("sound").onclick = (e) => {
  // The click that opens it would close it on its way up.
  e.stopPropagation();
  if ($("menu")?.classList.contains("volumes")) unmenu();
  else volumeMenu();
};
$("sound").oncontextmenu = switchSound;
$("cut").onclick = () => invoke("cut");
$("send").onclick = () => send(true);
$("tell").onclick = () => send(false);

// Typing @ in the message box suggests who is in the conversation, and / at its start the
// commands. The arrow keys choose, Enter or Tab takes the one chosen, Esc puts the list away.
let mention = null; // { from: where what it replaces begins, offers, at: the one chosen }

/// The commands `command.rs` reads, with what each does. `bare` ones may be sent as they are.
const COMMANDS = [
  ["me", "you do something, without a word"],
  ["it", "something happens, by nobody"],
  ["ooc", "say something out of character"],
  ["roll", "roll dice: 2d6+1, or one die", "bare"],
  ["vote", "everyone votes, then all votes are shown: Where? | here | there"],
  ["remind", "be told of something later: 20m check the oven"],
  ["to", "write to one of them alone, or to each of a group"],
  ["next", "let them go on, or one of them by name", "bare"],
];

/// A seat's tag as typed: its name without spaces.
const tagOf = (name) => name.replace(/[^\p{L}\p{N}]/gu, "");

function unmention() {
  $("mentions")?.remove();
  mention = null;
}

/// What to suggest after `before`, the text up to the caret: where what it replaces begins,
/// and for each its nodes and its text. `more`: there is something to pick after it too.
function offered(before) {
  const begins = (word, begun) => word.toLowerCase().startsWith(begun.toLowerCase());
  const seats = (begun) => view.cast.filter(([name]) => begins(tagOf(name), begun));
  const groups = (begun) => view.groups.filter(([name]) => begins(tagOf(name), begun));
  const groupName = ([name, names]) => [make("strong", "", name), make("small", "", ` ${sentence(names)}`)];
  let found = /^\/([a-z]*)$/i.exec(before);
  if (found) {
    // One that may be sent as it is and is typed in full: Enter sends it.
    const offers = COMMANDS.filter(([name, , bare]) => begins(name, found[1]) && !(bare && name === found[1].toLowerCase()));
    return {
      from: 0,
      offers: offers.map(([name, hint, bare]) => ({
        nodes: [make("strong", "", `/${name}`), make("small", "", hint)],
        text: bare ? `/${name}` : `/${name} `,
        more: name === "to",
      })),
      hint: "Ctrl+Enter adds it without asking for an answer",
    };
  }
  found = /^(\/(to|next)\s+)@?([\p{L}\p{N}]*)$/iu.exec(before);
  if (found) {
    const alone = found[2].toLowerCase() === "next";
    const named = seats(found[3]).filter(([name]) => !alone || tagOf(name).toLowerCase() !== found[3].toLowerCase());
    return {
      from: found[1].length,
      offers: [
        ...named.map((seat) => ({ nodes: [seatName(seat)], text: tagOf(seat[0]) + (alone ? "" : " ") })),
        ...(alone ? [] : groups(found[3]).map((group) => ({ nodes: groupName(group), text: `${tagOf(group[0])} ` }))),
      ],
    };
  }
  found = /(^|[^\p{L}\p{N}])@([\p{L}\p{N}]*)$/u.exec(before);
  if (!found) return { offers: [] };
  const space = view.spaced ? " " : "";
  const offers = seats(found[2]).map((seat) => ({ nodes: [seatName(seat)], text: `@${tagOf(seat[0])}${space}` }));
  offers.unshift(...groups(found[2]).map((group) => ({ nodes: groupName(group), text: `@${tagOf(group[0])}${space}` })));
  // With more than one seat, the whole table comes first.
  if (view.cast.length > 1 && begins(EVERYONE, found[2])) offers.unshift({ nodes: ["Everyone"], text: `@${EVERYONE}${space}` });
  return { from: before.length - found[2].length - 1, offers };
}

function suggest() {
  const typed = $("typed");
  const caret = typed.selectionStart === typed.selectionEnd;
  const { from, offers, hint } = caret ? offered(typed.value.slice(0, typed.selectionStart)) : { offers: [] };
  if (!offers.length) return unmention();
  const at = mention ? Math.min(mention.at, offers.length - 1) : 0;
  mention = { from, offers, at };
  const box = $("mentions") ?? document.createElement("div");
  box.id = "mentions";
  box.replaceChildren(
    ...offers.map(({ nodes }, i) => {
      const button = document.createElement("button");
      button.classList.toggle("on", i === at);
      button.append(...nodes);
      // Kept from taking the focus, so the message box stays the one typed in.
      button.onmousedown = (e) => e.preventDefault();
      button.onclick = (e) => {
        e.stopPropagation();
        mention.at = i;
        take();
      };
      return button;
    }),
    ...(hint ? [make("small", "", hint)] : []),
  );
  document.body.append(box);
  const place = typed.getBoundingClientRect();
  box.style.left = `${place.left}px`;
  box.style.bottom = `${innerHeight - place.top + 4}px`;
}

/// Put the chosen text where what was typed of it began.
function take() {
  const typed = $("typed");
  const { text, more } = mention.offers[mention.at];
  const { from } = mention;
  typed.value = typed.value.slice(0, from) + text + typed.value.slice(typed.selectionStart);
  typed.selectionStart = typed.selectionEnd = from + text.length;
  unmention();
  sendable();
  typed.focus();
  if (more) suggest();
}

$("typed").addEventListener("input", suggest);
$("typed").addEventListener("click", suggest);
$("typed").addEventListener("blur", unmention);

$("typed").addEventListener("keydown", (e) => {
  if (mention) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      mention.at = (mention.at + step + mention.offers.length) % mention.offers.length;
      suggest();
    } else if (e.key === "Enter" || e.key === "Tab") take();
    else if (e.key === "Escape") unmention();
    else return;
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  // Enter sends; with Shift it makes a new line.
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    send(!e.ctrlKey);
  }
});

document.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "n") {
    e.preventDefault();
    return invoke("open_window", { id: null });
  }
  if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "f") {
    e.preventDefault();
    if ($("history").classList.contains("folded")) $("fold").click();
    $("find-conv").focus();
    return $("find-conv").select();
  }
  if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key === ",") {
    e.preventDefault();
    return $("me-settings").click();
  }
  // In the editor and the terminals Esc is theirs.
  if (e.key !== "Escape" || e.target.closest?.("#work-main, #term-bottom, #term-wide")) return;
  // Esc closes the question, the menu or the settings if one is open, lets go of what is selected in
  // the list, and cuts a model off otherwise.
  if (!unask() && !unmenu() && !window.settingsClose?.() && !unselect()) invoke("cut");
});
window.addEventListener("blur", unmenu);
window.addEventListener("resize", unmenu);
$("kept").addEventListener("scroll", unmenu);
dragFiling($("kept"));

// Links open in the browser; the window itself never goes anywhere.
document.addEventListener("click", (e) => {
  const link = e.target.closest?.("a[href], .text a:not([role=link])");
  if (!link) return;
  e.preventDefault();
  followLink(link);
});
document.addEventListener("contextmenu", (e) => {
  unmenu();
  if (!e.target.closest("#lines, textarea, input, #code, #file-preview")) e.preventDefault();
});

(async () => {
  await listen("state", (e) => draw(e.payload));
  // Appearance changed in another window's settings.
  await listen("look", (e) => window.appearance(e.payload));
  await listen("hotkeys", (e) => window.hotkeysChanged(e.payload));
  await listen("phones", () => window.phonesChanged());
  await listen("settings-changed", () => window.settingsChanged());
  await listen("update", (e) => window.updateChanged(e.payload));
  await listen("level", (e) => {
    level = e.payload;
    $("bars").style.color = tone(level.tone);
    moveBars();
  });
  draw(await invoke("state"));
  invoke("update_status").then(window.updateAnswered);
  moveBars();
  $("typed").focus();
})();
