// Undo and redo in every text box of the page: Ctrl+Z, and Ctrl+Y or Ctrl+Shift+Z. The browser's own
// forgets all once the page changes a box's text itself (a preset, a tag, a snippet), and on Linux has
// no keys. The editor and the terminals are not text boxes: they have their own.

window.undo = (() => {
  const MOST = 300; // steps kept of a box
  const PAUSE = 1000; // ms without typing after which a new step begins
  const kept = new WeakMap(); // box -> { steps: [{ text, from, to }], at, kind, when, last, moved }
  const TYPES = ["text", "search", "url", "email", "tel", "password", "number"];

  /// Whether `box` is a text box whose changes are kept here.
  const ours = (box) =>
    (box?.tagName === "TEXTAREA" || (box?.tagName === "INPUT" && TYPES.includes(box.type))) && !box.closest(".xterm");
  /// Where the cursor is. A box for numbers does not say.
  const cursor = (box) => ({ from: box.selectionStart ?? null, to: box.selectionEnd ?? null });
  const start = (box) => void kept.set(box, { steps: [{ text: box.value, ...cursor(box) }], at: 0, kind: "", when: 0, last: box.value, moved: false });

  /// Take in the text as it is now. `kind` says what changed it, where typing did: more of the same goes
  /// in the same step.
  function keep(box, kind = "") {
    const its = kept.get(box);
    if (!its) return start(box);
    if (its.steps[its.at].text === box.value) return;
    const now = Date.now();
    const same = kind && kind === its.kind && now - its.when < PAUSE && its.at === its.steps.length - 1 && its.at > 0;
    if (same) its.steps.pop();
    else its.steps.length = its.at + 1;
    its.steps.push({ text: box.value, ...cursor(box) });
    if (its.steps.length > MOST) its.steps.shift();
    Object.assign(its, { at: its.steps.length - 1, kind, when: now });
  }

  /// Go a step back (-1) or forward (1), told to the page as typing is.
  function go(box, by) {
    if (box.disabled || box.readOnly) return;
    keep(box);
    const its = kept.get(box);
    const step = its.steps[its.at + by];
    if (!step) return;
    its.at += by;
    its.kind = "";
    its.moved = true;
    box.value = step.text;
    if (step.from !== null) box.setSelectionRange(step.from, step.to);
    box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: by < 0 ? "historyUndo" : "historyRedo" }));
  }

  // On the window and before the boxes' own handlers.
  const on = (name, run) => addEventListener(name, (e) => ours(e.target) && run(e, e.target), true);
  on("focusin", (e, box) => {
    keep(box);
    kept.get(box).last = box.value;
  });
  on("beforeinput", (e, box) => {
    // From the box's own menu.
    if (e.inputType === "historyUndo" || e.inputType === "historyRedo") {
      e.preventDefault();
      return go(box, e.inputType === "historyUndo" ? -1 : 1);
    }
    if (e.isComposing) return;
    // What the page changed is a step by itself, and undoing leads back to where the cursor was.
    keep(box);
    const its = kept.get(box);
    Object.assign(its.steps[its.at], cursor(box));
  });
  on("input", (e, box) => {
    if (e.isComposing || e.inputType?.startsWith("history")) return;
    keep(box, e.inputType === "insertText" || e.inputType?.startsWith("deleteContent") ? e.inputType : "");
    // A space ends the step, so words go one by one.
    if (e.data === " ") kept.get(box).kind = "";
  });
  on("keydown", (e, box) => {
    if (!e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
    const key = e.key.toLowerCase();
    const by = key === "z" ? (e.shiftKey ? 1 : -1) : key === "y" && !e.shiftKey ? 1 : 0;
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    go(box, by);
  });
  // The browser tells of a change as a box is left only when the last of it was typed.
  on("change", (e, box) => {
    const its = kept.get(box);
    if (its) Object.assign(its, { last: box.value, moved: false });
  });
  on("focusout", (e, box) => {
    const its = kept.get(box);
    if (its?.moved && its.last !== box.value) box.dispatchEvent(new Event("change", { bubbles: true }));
  });

  return {
    /// Before the page changes a box's text itself: what is there can be got back.
    keep: (box) => keep(box),
    /// The box begins anew, with nothing to undo: it holds something else now.
    start,
  };
})();
