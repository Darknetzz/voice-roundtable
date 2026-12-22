// How lists of presets, snippets, scenarios and agents are sorted, grouped by tag and searched, on
// the page and in the settings alike; and how conversations are put in folders or by date.

/// Items by their tags: `loose`, those with none, and `groups`, each tag (case ignored, its
/// first spelling shown) with every item that has it, in alphabetical order.
function tagged(items) {
  const loose = [];
  const byTag = new Map();
  for (const item of items) {
    const tags = item.tags ?? [];
    if (!tags.length) loose.push(item);
    for (const tag of tags) {
      const key = tag.toLowerCase();
      if (!byTag.has(key)) byTag.set(key, [tag, []]);
      if (!byTag.get(key)[1].includes(item)) byTag.get(key)[1].push(item);
    }
  }
  const groups = [...byTag.values()].sort(([a], [b]) => a.localeCompare(b, undefined, { sensitivity: "base" }));
  return { loose, groups };
}

/// Conversations by their folder: `folders`, each a name and what is in it, in alphabetical order,
/// and `loose`, those in none. All keep the order they came in.
function foldered(items) {
  const { loose, groups } = tagged(items.map((item) => ({ item, tags: item.folder ? [item.folder] : [] })));
  const held = (list) => list.map(({ item }) => item);
  return { folders: groups.map(([name, list]) => [name, held(list)]), loose: held(loose) };
}

/// Folders, as `foldered` gives them, with those in `pins` (a set of names, lower case) before the others.
function pinnedFirst(folders, pins) {
  const isPinned = ([name]) => pins.has(name.toLowerCase());
  return [...folders.filter(isPinned), ...folders.filter((folder) => !isPinned(folder))];
}

/// Midnight, local time, `days` before the day `now` (Unix ms) is in. By the calendar: a day is not
/// always 24 hours long.
function midnight(now, days = 0) {
  const day = new Date(now);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() - days).getTime();
}

/// Conversations by when their last message came, the latest first: a key, a label and what is under it
/// for each of the last days, then for each month. Those with nothing are left out.
function dated(items, now) {
  const days = [["today", "Today", 0], ["yesterday", "Yesterday", 1], ["week", "Last 7 days", 7], ["month", "Last 30 days", 30]];
  const since = days.map(([key, label, back]) => [key, label, midnight(now, back)]);
  const groups = new Map();
  for (const item of [...items].sort((a, b) => b.changed - a.changed)) {
    let [key, label] = since.find(([, , from]) => item.changed >= from) ?? [];
    if (!key) {
      const day = new Date(item.changed);
      key = `${day.getFullYear()}-${day.getMonth() + 1}`;
      label = day.toLocaleDateString(undefined, { month: "long", year: "numeric" });
    }
    if (!groups.has(key)) groups.set(key, [key, label, []]);
    groups.get(key)[2].push(item);
  }
  return [...groups.values()];
}

/// How the list of conversations can be grouped, and the ages past which it can leave them out: how many
/// days or months. The first of each unless another is picked.
const LIST_GROUPS = [["folder", "Folder"], ["date", "Date"], ["none", "None"]];
const LIST_AGES = [["never", "Never"], ["week", "7 days", 7, 0], ["month", "1 month", 0, 1], ["quarter", "3 months", 0, 3], ["year", "1 year", 0, 12]];

/// The conversations that are not older than `age` (one of `LIST_AGES`), counted in whole days, and those
/// `keep` holds on to whatever their age: `shown`; and the others, `older`. Both keep the order they came in.
function recent(items, age, now, keep) {
  const [, , days, months] = LIST_AGES.find(([name]) => name === age) ?? [];
  if (days === undefined) return { shown: [...items], older: [] };
  let from = midnight(now, days);
  if (months) {
    const day = new Date(now);
    // A month before the 31st may have no such day: then its last.
    const last = new Date(day.getFullYear(), day.getMonth() - months + 1, 0).getDate();
    from = new Date(day.getFullYear(), day.getMonth() - months, Math.min(day.getDate(), last)).getTime();
  }
  const stays = (item) => item.changed >= from || keep(item);
  return { shown: items.filter(stays), older: items.filter((item) => !stays(item)) };
}

/// What `localStorage`, which the windows share, holds under a name, or null.
function keptAs(name) {
  try {
    return JSON.parse(localStorage.getItem(name));
  } catch {
    return null;
  }
}
/// How the list of conversations is arranged: `group` and `age`.
function listing() {
  const kept = keptAs("arrange-conversation") ?? {};
  const one = (options, value) => (options.some(([name]) => name === value) ? value : options[0][0]);
  return { group: one(LIST_GROUPS, kept.group), age: one(LIST_AGES, kept.age) };
}
const arrangeList = (change) => localStorage.setItem("arrange-conversation", JSON.stringify({ ...listing(), ...change }));

/// The conversations that are not in a folder yet, by its name, case ignored; with an empty name,
/// those that are in any.
function toFile(items, folder) {
  return items.filter((item) => (item.folder ?? "").toLowerCase() !== folder.toLowerCase());
}

/// The ids from one to another as they are listed, both included, whichever comes first. The last
/// alone if the first is not listed.
function between(ids, from, to) {
  const [a, b] = [ids.indexOf(from), ids.indexOf(to)];
  if (b < 0) return [];
  return a < 0 ? [to] : ids.slice(Math.min(a, b), Math.max(a, b) + 1);
}

/// Tags with those in `off` (a set, lower case) taken out and those in `add` put after them, none twice.
function retagged(tags, add, off) {
  const kept = tags.filter((tag) => !off.has(tag.toLowerCase()));
  const have = new Set(kept.map((tag) => tag.toLowerCase()));
  return [...kept, ...add.filter((tag) => !have.has(tag.toLowerCase()) && have.add(tag.toLowerCase()))];
}

/// The hue a tag is drawn in, 0 to 359, worked out from its name (case ignored) so that it is the
/// same everywhere with nothing to keep.
function tagHue(tag) {
  let hash = 0;
  for (const c of tag.toLowerCase()) hash = (Math.imul(hash, 131) + c.codePointAt(0)) >>> 0;
  return hash % 360;
}
/// An element drawn in a tag's colour (`.hued` in style.css).
function tinted(node, tag) {
  node.classList.add("hued");
  node.style.setProperty("--hue", tagHue(tag));
  return node;
}
const tagBadge = (tag) => tinted(make("span", "badge", tag), tag);
/// An item's tags, shown after its name.
const tagBadges = (tags) => make("span", "tagline", ...tags.map(tagBadge));
/// Tags as typed, comma between them; the app tidies them when it saves.
const tagsOf = (typed) => typed.split(",").map((tag) => tag.trim()).filter(Boolean);
/// A tags box with the tags already in use under it: those matching the one being typed and not
/// yet in the box. Clicking one puts it in. `known`
/// gives those in use, `fixed` are tags it has without their being typed. `refill` offers them again.
function tagInput(input, known, fixed = []) {
  const offer = el("div", { className: "tags offer" });
  const fill = () => {
    const used = known();
    const typed = input.value.split(",");
    const part = typed.pop().trim().toLowerCase();
    const have = new Set(typed.map((tag) => tag.trim().toLowerCase()).filter(Boolean));
    // A tag typed out in full counts as in the box: the others are offered after it.
    const whole = used.some((tag) => tag.toLowerCase() === part);
    if (whole) have.add(part);
    const fits = used.filter((tag) => !have.has(tag.toLowerCase()) && (whole || tag.toLowerCase().includes(part)));
    offer.replaceChildren(
      ...fits.slice(0, 16).map((tag) => {
        const button = tinted(el("button", { className: "tag", type: "button", title: `Add the tag ${tag}` }, tag), tag);
        button.onmousedown = (e) => e.preventDefault(); // keep the box focused
        button.onclick = () => {
          const kept = typed.map((t) => t.trim()).filter(Boolean);
          if (whole) kept.push(input.value.split(",").pop().trim());
          input.value = [...kept, tag].join(", ") + ", ";
          input.dispatchEvent(new Event("input"));
          input.focus();
        };
        return button;
      }),
    );
    offer.hidden = !fits.length;
  };
  input.addEventListener("input", fill);
  fill();
  const line = fixed.length
    ? el("div", { className: "tag-line" }, ...fixed.map((tag) => el("span", { className: "tag fixed", title: "Added by itself" }, tag)), input)
    : input;
  const box = el("div", { className: "tall tag-input" }, line, offer);
  box.refill = fill;
  return box;
}
/// What narrows a list by tag: a menu of every tag its items have, any number to be picked, and after
/// it those that are, each taken away by a click. `picked` is a set of them in lower case, kept by the
/// caller; `changed` is told when it changed. Null when there are no tags; one no longer in use is let go.
function tagFilter(items, picked, changed) {
  const tags = tagged(items).groups.map(([tag]) => tag);
  const inUse = new Set(tags.map((tag) => tag.toLowerCase()));
  for (const key of [...picked]) if (!inUse.has(key)) picked.delete(key);
  if (!tags.length) return null;
  const toggle = (key) => {
    if (!picked.delete(key)) picked.add(key);
    draw();
    changed();
  };
  const options = tags.map((tag) => [tag.toLowerCase(), tag]);
  const many = { has: (key) => picked.has(key), face: tagBadge };
  const menu = adder(options, toggle, false, "Show only what has every tag picked", tags.length > 10, null, many);
  menu.replaceChildren(symbol("lucide/tag"), el("span", {}, "Tags"), symbol("chevron-down"));
  const held = make("div", "tag-filter");
  const draw = () => {
    const on = options.filter(([key]) => picked.has(key)).map(([key, tag]) => {
      const badge = tinted(el("button", { className: "tag on", title: `Stop filtering by ${tag}` }, tag, symbol("x")), tag);
      badge.onclick = () => toggle(key);
      return badge;
    });
    held.replaceChildren(menu, ...on);
  };
  draw();
  held.menu = menu;
  return held;
}

/// A group's heading in a list, if it has one: a badge when it is a tag of the items under it.
/// `byTag` is off where the list is grouped by something else, whose name may be a tag's too.
function groupHeading(heading, items, byTag = true) {
  if (heading === null) return [];
  const isTag = byTag && items.length > 0 && hasTags(items[0], [heading.toLowerCase()]);
  return [make("div", "group weak", isTag ? tagBadge(heading) : heading)];
}

/// What a preset or snippet is listed as, here and in the menus: its name, or its first words when
/// it has none.
const keptName = (item) => item.name.trim() || item.text.trim().slice(0, 40) || "Unnamed";

/// How each list can be sorted, the first unless another is picked. Agents are kept in an order of
/// their own; a new preset or snippet is kept last, so the newest first is that order backwards; a
/// scenario is a folder, with no order or date to go by but its title.
const BY_NAME = ["name", "Name"];
const SORTS = {
  agent: [["listed", "As listed"], BY_NAME],
  preset: [BY_NAME, ["newest", "Newest first"]],
  snippet: [BY_NAME, ["newest", "Newest first"]],
  scenario: [BY_NAME],
};

/// Items, given as they are kept, in the order `sort` says.
function inOrder(items, sort, nameOf) {
  if (sort === "newest") return [...items].reverse();
  const byName = (a, b) => nameOf(a).localeCompare(nameOf(b), undefined, { sensitivity: "base", numeric: true });
  return sort === "name" ? [...items].sort(byName) : items;
}
/// The same in the order picked for their list, for the menus that always group by tag.
const sorted = (kind, items, nameOf) => inOrder(items, arrangement(kind).sort, nameOf);

/// Whose instructions a preset is for, as listed; one kept without a kind is for any.
const PRESET_KINDS = [["group", "Group"], ["personality", "Personality"], ["any", "Any"]];
const presetKind = (preset) => preset.kind ?? "any";

/// Items as their list is arranged: [heading, items] for each group, or one with no heading.
/// By tag, an item is under each of its tags, and those with none come last.
function arranged(items, { sort, group }, nameOf) {
  const ordered = inOrder(items, sort, nameOf);
  if (group === "kind") return PRESET_KINDS.map(([kind, label]) => [label, ordered.filter((item) => presetKind(item) === kind)]).filter(([, held]) => held.length);
  const { loose, groups } = tagged(group === "tag" ? ordered : []);
  if (!groups.length) return [[null, ordered]];
  return loose.length ? [...groups, ["No tag", loose]] : groups;
}

/// How a list ("preset", "snippet", "scenario", "agent") is arranged: `sort` is one
/// of its `SORTS`, `group` is "none", "tag" or, for agents, "server" and, for presets, "kind". Kept in `localStorage`, which the
/// windows share; the items keep their places in the settings.
function arrangement(kind) {
  let kept = null;
  try {
    kept = JSON.parse(localStorage.getItem(`arrange-${kind}`));
  } catch {}
  // As kept before there was more than servers to group by.
  kept ??= kind === "agent" && localStorage.getItem("agents-grouped") === "1" ? { group: "server" } : {};
  const groups = ["tag", ...({ agent: ["server"], preset: ["kind"] }[kind] ?? [])];
  const sorts = SORTS[kind].map(([sort]) => sort);
  return { sort: sorts.includes(kept.sort) ? kept.sort : sorts[0], group: groups.includes(kept.group) ? kept.group : "none" };
}

/// Whether a settings list ("agent", "server", "connector") shows what is hidden in it too. Kept as
/// `arrangement` is; not shown until asked for.
const showsHidden = (kind) => localStorage.getItem(`show-hidden-${kind}`) === "1";
const showHidden = (kind, on) => localStorage.setItem(`show-hidden-${kind}`, on ? "1" : "0");

/// The Sort and Group menus of a list, or "" when there is nothing to arrange. `redraw` draws
/// the list again; `more` is what else it can be grouped by.
function arrangeMenus(kind, items, redraw, more = []) {
  if (items.length < 2) return "";
  const now = arrangement(kind);
  const menu = (what, label, options) => {
    const select = document.createElement("select");
    select.dataset.arrange = `${kind}-${what}`;
    select.append(...options.map(([value, text]) => new Option(text, value, false, value === now[what])));
    select.onchange = () => {
      localStorage.setItem(`arrange-${kind}`, JSON.stringify({ ...arrangement(kind), [what]: select.value }));
      redraw();
      // The menu may have been drawn again too: keep the keyboard on it.
      document.querySelector(`[data-arrange="${kind}-${what}"]`)?.focus();
    };
    const held = document.createElement("label");
    held.append(label, select);
    return held;
  };
  const groups = [...(items.some((item) => item.tags?.length) ? [["tag", "Tag"]] : []), ...more];
  const menus = document.createElement("div");
  menus.className = "arrange weak";
  if (SORTS[kind].length < 2 && !groups.length) return "";
  if (SORTS[kind].length > 1) menus.append(menu("sort", "Sort", SORTS[kind]));
  if (groups.length) menus.append(menu("group", "Group", [["none", "None"], ...groups]));
  return menus;
}

/// Whether every word `typed` is in the item's name, text or tags, case ignored.
function matches(item, typed) {
  const words = typed.toLowerCase().split(/\s+/).filter(Boolean);
  const hay = [item.name, item.title, item.text, item.summary, ...(item.tags ?? [])].filter(Boolean).join("\n").toLowerCase();
  return words.every((word) => hay.includes(word));
}

/// Whether the item has every tag in `picked` (lower case).
function hasTags(item, picked) {
  const own = (item.tags ?? []).map((tag) => tag.toLowerCase());
  return [...picked].every((tag) => own.includes(tag));
}
