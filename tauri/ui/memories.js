// Memories (the plugin): the card of one a seat proposes, the box one is written or changed in, and
// the page that lists them. A memory's text is a model's: shown as text, never as HTML.

/// Who a memory may be for: everyone, and then one agent each. `value` is empty for everyone.
/// `to` is who is sent it.
const forEveryone = (to) => ({ value: "", label: "Everyone", names: [], to });

/// Who is sent a memory. An agent removed from the settings has nobody named: its seats may still
/// sit in conversations, and those get theirs.
const sentTo = (to, all = false) =>
  all ? `Sent to ${[...to, "any other seat that uses memories"].join(", ")}.` : (to.length ? `Sent to ${to.join(", ")}.` : "Sent only where a seat made from it is still in a conversation.");

/// Write a memory or change one: its text, who it is for and whether it is pinned. `save` is given
/// all three, and what it refuses with is shown in the box, which stays.
function memoryBox({ title, text, choices, whose, pinned, verb = "Keep", max = 300, save }) {
  const words = el("textarea", { rows: 3, maxLength: max, value: text, ariaLabel: "Memory" });
  const pick = el("select", {}, ...choices.map(({ value, label }) => el("option", { value, selected: value === whose }, label)));
  const pin = el("input", { type: "checkbox", checked: pinned });
  const goes = make("p", "weak");
  const wrong = el("p", { className: "bad", role: "alert", hidden: true });
  const keep = el("button", {}, verb);
  const look = () => {
    goes.textContent = sentTo(choices.find(({ value }) => value === pick.value)?.to ?? [], !pick.value);
    keep.disabled = !words.value.trim();
  };
  words.oninput = pick.onchange = look;
  keep.onclick = async () => {
    keep.disabled = true;
    try {
      await save({ text: words.value, whose: pick.value, pinned: pin.checked });
      if (keep.isConnected) unask();
    } catch (e) {
      wrong.textContent = `${e}`;
      wrong.hidden = false;
      keep.disabled = false;
    }
  };
  const cancel = el("button", { onclick: unask }, "Cancel");
  look();
  overlay(
    make(
      "section",
      "memory-box",
      el("h3", {}, title),
      words,
      make("div", "pick", el("label", {}, "For ", pick), el("label", { className: "check" }, pin, "Pinned"), help("Pinned", "Always told to those it is for. One that is not pinned is found only when a seat searches for it, which takes a model with tools.")),
      goes,
      wrong,
      make("div", "buttons", cancel, keep),
    ),
  );
  words.focus();
}

/// Who a memory from the conversation on screen may be for: everyone, or a seat's agent alone, which
/// is every seat of that agent (`Engine::reached`).
const choicesHere = () => [
  forEveryone(view.remembers[0]),
  ...view.remembers[1].filter(([name, names]) => names[0] === name).map(([name, names, to]) => ({ value: name, label: `${names.join(" and ")} alone`, names, to })),
];

const FATES = { asked: "Waiting for you", kept: "Kept", dismissed: "Dismissed" };

/// A memory a seat proposes, drawn into `line`: nothing is kept before you say so.
function memoryCard(line, shown) {
  const [shared, fate] = shown.proposed;
  const who = make("span", "", shown.name);
  if (shown.colour) who.style.color = rgb(shown.colour);
  if (shown.seat) opens(who, shown.seat);
  const head = make("div", "name", who, " proposes to remember", make("span", `job ${fate}`, FATES[fate]));
  line.append(head, make("div", "text", shown.text));
  if (fate !== "asked") {
    if (fate === "kept") line.append(make("div", "weak", shared ? "For everyone" : `For ${shown.name}'s agent alone`));
    return line;
  }
  const index = view.lines.indexOf(shown);
  const no = el("button", { onclick: () => invoke("drop_memory", { index, edition: view.edition }) }, "Dismiss");
  if (!view.remembers) {
    line.append(make("div", "weak", "Memories are off here."), make("div", "pick", no));
    return line;
  }
  const choices = choicesHere().filter(({ value, names }) => !value || names.includes(shown.name));
  const own = choices.find(({ value }) => value);
  const whose = shared || !own ? "" : own.value;
  const chosen = choices.find(({ value }) => value === whose);
  const save = ({ text, whose, pinned }, edition = view.edition) => invoke("keep_memory", { index, edition, text, shared: !whose, pinned });
  const keep = el("button", { title: "Keep it, pinned: always told to those it is for" }, whose || shared ? "Keep" : "Keep for everyone");
  keep.onclick = () => save({ text: shown.text, whose, pinned: true }).catch(toast);
  const edit = el("button", {}, "Edit…");
  edit.onclick = () => {
    const { edition } = view;
    memoryBox({ title: "Remember", text: shown.text, choices, whose, pinned: true, save: (memory) => save(memory, edition) });
  };
  const lone = shared || own ? "" : `${shown.name} came here before agents had memories of their own. `;
  line.append(make("div", "weak", `${lone}For ${whose ? chosen.label : "everyone"}. ${sentTo(chosen.to, !whose)}`), make("div", "pick", keep, edit, no));
  return line;
}

/// Remember something said in the conversation: the message's text, to cut down to the fact. One
/// said in private starts as its seat's alone.
function rememberThis(shown) {
  const choices = choicesHere();
  const lone = shown.locked && choices.find(({ names }) => names.some((name) => [shown.who?.[0], shown.other?.[0]].includes(name)));
  memoryBox({
    title: "Remember",
    text: shown.text.replace(/\s+/g, " ").trim().slice(0, 300),
    choices,
    whose: lone ? lone.value : "",
    pinned: true,
    save: ({ text, whose, pinned }) => invoke("remember", { text, whose: whose || null, pinned }),
  });
}

/// The Memories page: all of them by whom they are for. It asks for them as it is drawn.
/// `headed` is how `settings.js` writes a heading with its ?.
function memoriesPage(headed) {
  const seek = el("input", { type: "text", spellcheck: false, placeholder: "Search memories", ariaLabel: "Search memories" });
  const list = make("div", "memories");
  const add = el("button", { disabled: true }, symbol("plus"), "Add a memory");
  let held = null;
  const ask = (name, args = {}) => invoke("plugin", { id: "memories", name, args });
  const load = async () => {
    try {
      held = await ask("list");
    } catch (e) {
      // Just turned on, the app may not have heard of it yet.
      held = null;
      list.replaceChildren(make("p", "weak", `${e}`));
      if (`${e}`.includes("plugin is off")) setTimeout(() => list.isConnected && load(), 700);
    }
    add.disabled = !held;
    if (held) draw();
  };
  // An agent without an id gets one once it is given a memory.
  const valueOf = (agent) => agent.id || `new:${agent.name}`;
  const choices = () => [forEveryone(held.everyone), ...held.agents.map((agent) => ({ value: valueOf(agent), label: `${agent.name} alone`, to: [agent.to] }))];
  const ownerOf = (whose) => (whose.startsWith("new:") ? invoke("agent_id", { name: whose.slice(4) }) : whose);
  const box = (memory) => {
    const owner = memory?.owner;
    const all = choices();
    // One whose agent is gone stays where it is unless it is given to another.
    if (owner && !all.some(({ value }) => value === owner.id)) all.push({ value: owner.id, label: `${owner.name} (removed)`, to: [] });
    memoryBox({
      title: memory ? "Edit memory" : "Add a memory",
      text: memory?.text ?? "",
      choices: all,
      whose: owner?.id ?? "",
      pinned: memory?.pinned ?? true,
      verb: memory ? "Save" : "Add",
      max: held.max,
      save: async ({ text, whose, pinned }) => {
        const moved = whose !== (owner?.id ?? "");
        if (!memory) await ask("add", { text, owner: await ownerOf(whose), pinned });
        else await ask("change", { id: memory.id, text, pinned, ...(moved ? { owner: await ownerOf(whose) } : {}) });
        await load();
      },
    });
  };
  const row = (memory) => {
    const talk = view?.history?.find((one) => one.id === memory.conversation);
    const when = new Date(memory.at).toLocaleDateString();
    const from = `Added ${when} by ${memory.by}${talk ? `, in “${talk.title}”` : ""}`;
    const pin = squareButton(memory.pinned ? "lucide/pin" : "lucide/pin-off", memory.pinned ? "Pinned: always told. Click to unpin" : "Not pinned: found by a search. Click to pin", () =>
      ask("change", { id: memory.id, pinned: !memory.pinned }).then(load, toast));
    pin.classList.toggle("on", memory.pinned);
    pin.ariaPressed = `${memory.pinned}`;
    const edit = squareButton("pencil", "Edit, or give it to another", () => box(memory));
    const drop = squareButton("trash", "Delete", () =>
      askDelete(`Delete “${memory.text}”? No seat will know it from its next reply on.`, () => ask("delete", { id: memory.id }).then(load, toast)));
    return make("div", "memory", make("div", "stack", el("span", {}, memory.text), el("small", { className: "weak" }, from)), pin, edit, drop);
  };
  function draw() {
    const words = seek.value.toLowerCase().split(/\s+/).filter(Boolean);
    const found = held.memories.filter((memory) => words.every((word) => memory.text.toLowerCase().includes(word))).reverse();
    const groups = [["", "Everyone", held.everyone]];
    for (const agent of held.agents) if (agent.id) groups.push([agent.id, agent.name, [agent.to]]);
    for (const { owner } of held.memories) if (owner && !groups.some(([id]) => id === owner.id)) groups.push([owner.id, `${owner.name} (removed)`, []]);
    const parts = groups.flatMap(([id, name, to]) => {
      const own = found.filter((memory) => (memory.owner?.id ?? "") === id);
      return own.length ? [el("h3", {}, name), make("p", "weak", sentTo(to, !id)), ...own.map(row)] : [];
    });
    list.replaceChildren(...(parts.length ? parts : [make("p", "weak", held.memories.length ? "Nothing found." : "No memories yet. Seats propose them in a conversation, or add one here.")]));
  }
  seek.oninput = () => held && draw();
  add.onclick = () => box(null);
  load();
  return [headed("h2", "Memories", "Short facts seats know in every conversation that uses memories. A shared one is known to all, a private one to its agent alone. What you change counts from the next reply."), make("div", "memory-tools", seek, add), list];
}
