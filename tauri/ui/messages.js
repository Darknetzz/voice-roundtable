// Messages edited and deleted. One that was only just sent goes back in the message box, and its
// answer stops; an older one is changed where it stands, or asked again in place of what came after.

// Both take the line's place as it is drawn: by the time they are pressed it may be drawn from an
// older state.

/// The button that edits a line, in a list: empty for one that is not yours.
function editButton(shown) {
  if (shown.kind !== "me") return [];
  const index = view.lines.indexOf(shown);
  const title = shown.fresh ? "Edit: stop the answer and take it back to the message box" : "Edit";
  return [rowButton("pencil", title, () => (shown.fresh ? takeBack(index) : editBox(shown, index)))];
}

/// The entry of a line's menu that deletes it, or null for one that cannot be.
function deleteEntry(shown) {
  if (!["me", "model", "aside"].includes(shown.kind)) return null;
  const index = view.lines.indexOf(shown);
  return ["Delete", () => deleteBox(shown, index), true, "trash"];
}

/// Take the message just sent back into the box, for those it was for. Not over something being
/// written: that may be for others.
async function takeBack(index) {
  if ($("typed").value.trim() || view.attached.length) return toast("Send or clear the message you are writing first");
  const from = { current: view.current, key: view.key };
  let back;
  try {
    back = await invoke("take_back", { index, edition: view.edition });
  } catch (e) {
    return toast(e);
  }
  const draft = { text: back[0], to: back[1] };
  if (!drafts.shown(from)) return drafts.file(from, draft);
  fill(draft);
  addressing();
  sendable();
  $("typed").focus();
}

/// What goes with everything after the line at `index`: how many messages, and what stays done.
function following(index) {
  // One sent to several seats alone is a line for each: the others go with it either way.
  const [line, rest] = [view.lines[index], view.lines.slice(index + 1)];
  const copy = (other) => line.kind === "me" && line.locked && other.locked && other.kind === "me" && other.at === line.at && other.text === line.text;
  const own = rest.findIndex((other) => !copy(other));
  const after = own < 0 ? [] : rest.slice(own);
  const messages = after.filter(({ kind }) => kind === "me" || kind === "model").length;
  const done = [
    [({ kind, job }) => kind === "worked" || (kind === "task" && ["done", "failed"].includes(job)), "the work of code agents"],
    [({ kind, proposed }) => kind === "remember" && proposed[1] === "kept", "memories you kept"],
    [({ kind }) => kind === "tool", "what tools did"],
  ].flatMap(([is, what]) => (after.some(is) ? [what] : []));
  return { after: after.length > 0, messages, stays: done.length ? ` Not undone: ${sentence(done)}.` : "" };
}

/// "the message", "the 3 messages".
const theMessages = (n) => (n === 1 ? "the message" : `the ${n} messages`);

/// Said where your changes to the summary may go with a message at `index` or after it.
const summaryGoes = (index) =>
  view.summary?.edited && index < view.summary.covers ? " If the summary tells of it, that is written again without your changes." : "";

/// Change an older message: its text alone, or have it answered again.
function editBox(shown, index) {
  const { edition } = view;
  const { messages, stays } = following(index);
  const words = el("textarea", { rows: 6, value: shown.text, ariaLabel: "Message" });
  const wrong = el("p", { className: "bad", role: "alert", hidden: true });
  const send = async (again) => {
    try {
      await invoke("edit_message", { index, edition, text: words.value, again });
      if (words.isConnected) unask();
    } catch (e) {
      wrong.textContent = `${e}`;
      wrong.hidden = false;
    }
  };
  const save = el("button", { title: "Change the text. Nobody answers it anew", onclick: () => send(false) }, "Save");
  const again = el("button", { className: "danger", onclick: () => send(true) }, "Save and ask again");
  words.oninput = () => (save.disabled = again.disabled = !words.value.trim() && !shown.files?.length);
  const goes = `${messages ? `Asking again deletes ${theMessages(messages)} after it for good.${stays}` : ""}${summaryGoes(index)}`.trim();
  const cancel = el("button", { onclick: unask }, "Cancel");
  overlay(make("section", "memory-box", el("h3", {}, "Edit message"), words, make("p", "weak", goes), wrong, make("div", "buttons", cancel, again, save)));
  words.focus();
}

/// Delete a message or a reply: it alone, or all after it too.
function deleteBox(shown, index) {
  const { edition } = view;
  const { after, messages, stays } = following(index);
  const go = (rest) => () => invoke("delete_message", { index, edition, rest }).catch(toast);
  if (shown.fresh) return askDelete("Delete this message? Its answer stops.", go(false));
  if (!after) return askDelete(`Delete this message?${summaryGoes(index)}`, go(false));
  const rest = messages ? `This and ${theMessages(messages)} after it` : "This and what came after it";
  ask(`Delete this message? It is gone for good.${stays && ` With what came after it:${stays}`}${summaryGoes(index)}`, [["Only this", go(false), true], [rest, go(true), true], ["Keep it"]]);
}
