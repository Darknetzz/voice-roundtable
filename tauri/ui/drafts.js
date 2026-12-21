// What is typed and not sent yet, kept for each conversation: the window has one message box, and
// shows another conversation in the same page. Pure: app.js reads and fills the box. In memory
// only, so a draft goes when its window closes.

/// A conversation is known by its saved number (`current`) or, until it has one, by the app's own
/// for it while it is open (`key`).
window.drafts = (() => {
  const kept = new Map();
  let here = null; // the conversation in the box
  const name = ({ current, key }) => (current == null ? `key ${key}` : `id ${current}`);
  const EMPTY = { text: "", to: [] };
  const put = (at, draft) => (draft.text || draft.to.length ? kept.set(at, draft) : kept.delete(at));

  return {
    /// The page shows conversation `now`, with `box` in the message box. Gives back what the box is
    /// to hold instead, or null when it stays: the same one, which may have got its number just now.
    show(now, box) {
      const was = here;
      here = { current: now.current, key: now.key };
      const same = was && (name(was) === name(here) || (was.key === here.key && was.current == null));
      // What was filed under it before it had its number goes by that now.
      if (here.current != null && kept.has(`key ${here.key}`)) {
        kept.set(name(here), kept.get(`key ${here.key}`));
        kept.delete(`key ${here.key}`);
      }
      if (same) return null;
      // Typed before the first state came: it belongs to the first one shown.
      if (!was) return kept.has(name(here)) ? this.take() : null;
      put(name(was), box);
      return this.take();
    },
    /// The draft of the conversation in the box, no longer kept: the box has it.
    take() {
      const draft = kept.get(name(here)) ?? EMPTY;
      kept.delete(name(here));
      return draft;
    },
    /// Whether conversation `one` is the one in the box.
    shown: (one) => !!here && (name(one) === name(here) || (one.key != null && one.key === here.key)),
    /// File a draft for a conversation that is not in the box.
    file: (one, draft) => put(name(one), draft),
    /// The draft filed for a conversation, if any.
    filed: (one) => kept.get(name(one)),
    /// Whether any is kept, besides what is in the box.
    any: () => kept.size > 0,
    /// Conversation `id` is deleted.
    forget: (id) => kept.delete(`id ${id}`),
  };
})();
