// Reactions: the emoji under a message, and the menu one is picked from. The app decides what is one
// emoji and who may put it where.

/// The emoji a click away. Any other is typed.
const REACTIONS = ["👍", "❤️", "😂", "😮", "😢", "👎"];

/// Put an emoji on the line at `index`, or take yours off it.
const react = (index, emoji, edition = view.edition) => invoke("react", { index, edition, emoji }).catch(toast);

/// The button that opens the menu, in a list: empty for a line that takes none.
function reactButton(shown) {
  if (!shown.reactable) return [];
  const index = view.lines.indexOf(shown);
  const button = rowButton("lucide/face-slightly-smiling-plus", "React", () => reactMenu(button, shown, index));
  button.setAttribute("aria-haspopup", "menu");
  return [button];
}

function reactMenu(button, shown, index) {
  const { edition } = view;
  const mine = new Set(shown.reactions.filter(([, , own]) => own).map(([emoji]) => emoji));
  const pick = (emoji) => (unmenu(), react(index, emoji, edition));
  const quick = REACTIONS.map((emoji) =>
    el("button", { className: mine.has(emoji) ? "emoji mine" : "emoji", title: mine.has(emoji) ? "Take it off" : "", onclick: () => pick(emoji) }, emoji),
  );
  const other = el("input", { className: "find", placeholder: "Other", title: LINUX ? "Any emoji, typed or pasted" : "Any emoji: Win+. opens Windows' own list", ariaLabel: "Another emoji", spellcheck: false });
  other.onkeydown = (e) => {
    if (e.key !== "Enter" || !other.value.trim()) return;
    e.preventDefault();
    pick(other.value.trim());
  };
  const row = make("div", "reacting", ...quick, other);
  row.onclick = (e) => e.stopPropagation();
  const at = button.getBoundingClientRect();
  popup({ clientX: at.left, clientY: at.bottom }, []);
  const box = $("menu");
  box.append(row);
  // Its width is only known now.
  box.style.left = `${Math.max(4, Math.min(at.left, innerWidth - box.offsetWidth - 4))}px`;
  fitMenu(box);
  menuLine = button;
  other.focus();
}

/// The emoji on a line, each with how many put it there, in a list: empty for a line with none. A click
/// puts yours beside them, or takes it off.
function reactionRow(shown) {
  if (!shown.reactions?.length) return [];
  const index = view.lines.indexOf(shown);
  const chips = shown.reactions.map(([emoji, names, mine]) => {
    const button = el("button", { className: mine ? "reaction mine" : "reaction", title: names.join(", "), onclick: () => react(index, emoji) }, emoji);
    button.setAttribute("aria-label", `${emoji} ${names.join(", ")}`);
    button.setAttribute("aria-pressed", mine);
    if (names.length > 1) button.append(make("span", "", `${names.length}`));
    return button;
  });
  return [make("div", "reactions", ...chips)];
}
