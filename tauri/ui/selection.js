// Several conversations of the list selected at once: Ctrl+click and Shift+click, the bar above the
// list, and what can be done with all of them; and dragging them, or one, into a folder or among the pinned. The app is
// told of one after the other.

/// The conversations selected, by id: only ones the list shows (`onlyShown`).
const selection = new Set();
/// The one clicked last, which Shift+click selects from.
let selectedFrom = null;

const selectedOnes = () => view.history.filter((c) => selection.has(c.id));

/// Select a conversation, or let it go.
function select(id) {
  if (!selection.delete(id)) selection.add(id);
  selectedFrom = id;
  conversations();
}
/// Select from the one clicked last to this one, as they stand in the list. With none, from the one open.
function selectTo(id) {
  for (const one of between(shownIds(), selectedFrom ?? view.current, id)) selection.add(one);
  conversations();
}
/// Let all go. True if there were any.
function unselect() {
  selectedFrom = null;
  if (!selection.size) return false;
  selection.clear();
  conversations();
  return true;
}
/// Let go of those the list no longer shows, so that nothing out of sight is deleted.
function onlyShown() {
  if (!selection.size) return;
  const shown = new Set(shownIds());
  for (const id of [...selection]) if (!shown.has(id)) selection.delete(id);
}

/// Tell the app `command` of each conversation, one after the other. `more` gives what else it is told.
async function each(list, command, more) {
  for (const c of list) await invoke(command, { id: c.id, ...more(c) });
}

/// Put conversations in a folder, which is opened so that they are not lost from sight.
function fileUnder(list, folder) {
  if (folder) foldFolder(folder, false);
  return each(list, "file_conversation", () => ({ folder }));
}
/// The menu of folders to put conversations in, with a tick at the one all are in.
function folderEntries(list) {
  const allIn = (name) => list.every((c) => c.folder?.toLowerCase() === name.toLowerCase());
  const folders = foldered(view.history).folders.map(([name]) => [name, () => fileUnder(list, name), false, allIn(name) ? "check" : "lucide/folder"]);
  return [
    ...folders,
    ...(folders.length ? [null] : []),
    ...(list.some((c) => c.folder) ? [["No folder", () => fileUnder(list, ""), false, "lucide/folder-minus"]] : []),
    ["New folder…", () => folderBox("New folder", "", "Create", (name) => fileUnder(list, name)), false, "lucide/folder-plus"],
  ];
}

/// The ids of the conversations being dragged, or null. The list is not drawn again meanwhile: that
/// would take the row held out of it, and end the drag.
let dragging = null;

/// Pin conversations, or let them go when all are pinned: what it is called, does and looks like.
function pinSeveral(list) {
  const off = list.every((c) => c.pinned);
  return [off ? "Unpin" : "Pin", () => each(list, "pin_conversation", () => ({ pinned: !off })), false, off ? "lucide/pin-off" : "lucide/pin"];
}

/// Let conversations be dragged in the list `box`: onto a folder to put them in it, onto the pinned ones
/// to pin them, elsewhere to take them out of their folder. One of several selected takes the others with it.
function dragFiling(box) {
  const clear = () => [box, ...box.querySelectorAll(".into")].forEach((one) => one.classList.remove("into"));
  /// What the pointer is over, the folder that is or whether it is the pinned ones, and which of those
  /// dragged are not in it yet.
  const over = (e) => {
    const group = e.target.closest?.(".folder-group");
    const folder = group?.dataset.folder ?? "";
    const pins = group?.dataset.pins !== undefined;
    const held = view.history.filter((c) => dragging.has(c.id));
    return { target: group ?? box, folder, pins, moved: pins ? held.filter((c) => !c.pinned) : toFile(held, folder) };
  };
  box.addEventListener("dragstart", (e) => {
    const id = Number(e.target.dataset?.id);
    if (!id) return;
    unmenu();
    dragging = new Set(selection.has(id) ? selection : [id]);
    e.dataTransfer.effectAllowed = "move";
    // A type of its own: dropped on a text box, it types nothing.
    e.dataTransfer.setData("application/x-roundtable-conversations", "");
    for (const row of box.querySelectorAll("[data-id]")) row.classList.toggle("dragged", dragging.has(Number(row.dataset.id)));
  });
  box.addEventListener("dragover", (e) => {
    if (!dragging) return;
    clear();
    const { target, moved } = over(e);
    if (!moved.length) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    target.classList.add("into");
  });
  box.addEventListener("dragleave", (e) => box.contains(e.relatedTarget) || clear());
  box.addEventListener("drop", (e) => {
    if (!dragging) return;
    e.preventDefault();
    const { folder, pins, moved } = over(e);
    if (!moved.length) return;
    if (pins) each(moved, "pin_conversation", () => ({ pinned: true }));
    else fileUnder(moved, folder);
  });
  box.addEventListener("dragend", () => {
    dragging = null;
    clear();
    for (const row of box.querySelectorAll(".dragged")) row.classList.remove("dragged");
    conversations();
  });
}

/// Add tags to conversations and take some off. A tag not touched stays on those that have it.
function tagsOfSeveral(list) {
  const off = new Set();
  const typed = el("input", { type: "text", spellcheck: false, placeholder: "work, ideas", ariaLabel: "Tags to add, comma between them" });
  const have = tagged(list).groups.map(([tag, items]) => {
    const all = items.length === list.length;
    const button = tinted(el("button", { className: "tag", type: "button", ariaPressed: "false" }, all ? tag : `${tag} · ${items.length}`), tag);
    button.title = `Take ${tag} off ${all ? "all of them" : `the ${items.length} that ${items.length === 1 ? "has" : "have"} it`}`;
    button.onclick = () => {
      const key = tag.toLowerCase();
      if (!off.delete(key)) off.add(key);
      button.classList.toggle("off", off.has(key));
      button.ariaPressed = `${off.has(key)}`;
      typed.dispatchEvent(new Event("input"));
    };
    return button;
  });
  const field = make("div", "", tagInput(typed, conversationTags), make("p", "weak", have.length ? "Added to all of them. Click a tag they have to take it off:" : "Added to all of them. Comma between tags."));
  if (have.length) field.append(make("div", "tags", ...have));
  const ids = new Set(list.map((c) => c.id));
  typeBox(`Tags of ${list.length} conversations`, typed, field, "Save", (value) => {
    // As they are now: another window may have changed them meanwhile.
    const changed = view.history.filter((c) => ids.has(c.id)).map((c) => ({ id: c.id, had: c.tags, tags: retagged(c.tags, tagsOf(value), off) }));
    return each(changed.filter(({ had, tags }) => `${had}` !== `${tags}`), "tag_conversation", ({ tags }) => ({ tags }));
  }, (value) => tagsOf(value).length || off.size);
}

/// Delete conversations, once the user has said so. The one open goes last: the app opens an empty
/// one in its place. `which` says which they are.
function deletingSeveral(list, which = `${list.length} conversations`) {
  const open = list.filter((c) => c.id === view.current);
  const order = [...list.filter((c) => c.id !== view.current), ...open];
  const gone = async () => {
    for (const { id } of order) {
      drafts.forget(id);
      await invoke("delete_conversation", { id });
    }
  };
  askDelete(`Delete ${which}? Their messages and attached files are gone for good.`, () => {
    if (open.length) leaving("Deleting this conversation", () => interrupting("Deleting this conversation", gone));
    else gone();
  });
}

/// Archive them, or bring them back when all are archived: what it is called, does and looks like.
function archiveSeveral(list) {
  const back = list.every((c) => c.archived);
  return [back ? "Back to the list" : "Archive", () => each(list, "archive_conversation", () => ({ archived: !back })), false, back ? "archive-arrow-up" : "archive"];
}

/// What a group of the list, such as a folder, has in its menu for all conversations in it. `list` is those,
/// less archived ones, which are listed elsewhere and left alone. The question names the pinned: they are
/// listed apart from their folder.
function groupEntries(name, list) {
  const count = list.length;
  const pins = list.filter((c) => c.pinned).length;
  const apart = pins && pins < count ? `, ${pins} of them pinned` : "";
  const which = `${count === 1 ? "the one conversation" : `all ${count} conversations`} in “${name}”${apart}`;
  return [
    [`Archive all (${count})`, () => each(list, "archive_conversation", () => ({ archived: true })), false, "archive"],
    [`Delete all (${count})`, () => deletingSeveral(list, which), true, "trash"],
  ];
}

/// The menu of all that is selected.
function selectionMenu(at, list) {
  const muted = list.every((c) => c.muted);
  // A scenario is never open to other conversations.
  const open = list.filter((c) => !c.character);
  const withheld = open.every((c) => c.withheld);
  popup(at, [
    `${list.length} conversations`,
    pinSeveral(list),
    ["Folder", folderEntries(list), false, "lucide/folder"],
    ["Tags…", () => tagsOfSeveral(list), false, "lucide/tag"],
    null,
    [muted ? "Unmute" : "Mute", () => each(list, "mute_conversation", () => ({ muted: !muted })), false, muted ? "lucide/bell" : "lucide/bell-off"],
    archiveSeveral(list),
    ...(open.length
      ? [[
          withheld ? "Let other conversations read them" : "Keep from other conversations",
          () => each(open, "withhold_conversation", () => ({ withheld: !withheld })),
          false,
          withheld ? "lucide/eye" : "lucide/eye-off",
        ]]
      : []),
    ["Delete", () => deletingSeveral(list), true, "trash"],
    null,
    ["Clear the selection", unselect, false, "x"],
  ]);
}

/// The bar above the list, there while something is selected.
function drawSelection() {
  const bar = $("selected");
  const list = selectedOnes();
  bar.hidden = !list.length;
  if (!list.length) return bar.replaceChildren();
  const one = list.length === 1;
  const under = (e) => {
    const at = e.currentTarget.getBoundingClientRect();
    return { clientX: at.left, clientY: at.bottom };
  };
  const [archive, archiving, , box] = archiveSeveral(list);
  const buttons = [
    ["lucide/folder", "Folder", (e) => popup(under(e), folderEntries(list))],
    ["lucide/tag", "Tags…", () => (unmenu(), one ? tagsOfConversation(list[0]) : tagsOfSeveral(list))],
    [box, archive, () => (unmenu(), archiving())],
    ["trash", "Delete", () => (unmenu(), one ? deleting(list[0].id, list[0].title) : deletingSeveral(list))],
    ["x", "Clear the selection · Esc", () => (unmenu(), unselect())],
  ].map(([face, title, act]) => {
    const button = rowButton(face, title, act);
    button.className = "square plain";
    button.ariaLabel = title;
    return button;
  });
  bar.replaceChildren(make("span", "", `${list.length} selected`), ...buttons);
}
