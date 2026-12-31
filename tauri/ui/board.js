// The board (the plugin): one document that you and the seats write together, beside the messages, and the
// lines that tell what a seat did to it. What seats wrote goes through `markdown()` or is shown as text.

(() => {
  const LEAST = 220;
  const USUAL = 340;
  const pane = $("board");
  // What is being typed in each conversation, by its key, with the text it is typed over.
  const typing = new Map();
  let drawn = "";

  const isOpen = () => pluginOn("board") && localStorage.getItem("board-open") === "1";
  const button = el("button", { className: "square plain", title: "Show or hide the board" }, symbol("lucide/clipboard-list"));
  button.id = "show-board";
  button.onclick = () => {
    localStorage.setItem("board-open", isOpen() ? "0" : "1");
    boardPane();
    window.work?.place?.();
  };

  /// Its button for the conversation's top line.
  window.boardButtons = () => (pluginOn("board") ? [make("span", "work-buttons", button)] : []);

  /// Show the board as it is now. One being typed in is left alone.
  window.boardPane = () => {
    const open = isOpen();
    const [on, text] = view.board;
    button.classList.toggle("on", open);
    // Something is on it, and it is folded away.
    button.classList.toggle("written", !open && !!text);
    if (pane.hidden === open) pane.hidden = !open;
    if (!open) return void (drawn = "");
    pane.style.width = `${Number(localStorage.getItem("board-width")) || USUAL}px`;
    const mine = typing.get(view.key);
    const key = JSON.stringify([view.key, on, mine ? null : text]);
    if (key === drawn) return;
    drawn = key;
    const grip = make("div");
    grip.id = "board-grip";
    grip.title = "Drag to resize";
    resizes(grip);
    pane.replaceChildren(grip, ...(mine ? writing(view.key, mine) : reading(on, text)));
  };

  function reading(on, text) {
    const edit = el("button", { onclick: () => write(text) }, symbol("pencil"), text ? "Edit" : "Write on it");
    const head = make("div", "board-head", el("h3", {}, "Board"), edit);
    const body = make("div", "text");
    if (text) body.innerHTML = markdown(text);
    else body.append(el("p", { className: "weak" }, on ? "Nothing here yet. You and the seats can write on it: plans, decisions, drafts." : "Nothing here yet."));
    const off = on ? [] : [el("p", { className: "weak" }, "Seats are not shown the board in this conversation: Instructions in its settings turns it on.")];
    return [head, ...off, body];
  }

  function write(text) {
    typing.set(view.key, { was: text, text });
    boardPane();
    pane.querySelector("textarea").focus();
  }

  function writing(key, mine) {
    const box = el("textarea", { value: mine.text, ariaLabel: "The board, as Markdown", placeholder: "## Plan\n- …", spellcheck: false });
    const wrong = el("p", { className: "bad", role: "alert", hidden: true });
    const done = () => {
      typing.delete(key);
      boardPane();
    };
    const save = el("button", { className: "accent" }, "Save");
    save.onclick = async () => {
      save.disabled = true;
      try {
        await invoke("edit_board", { key, was: mine.was, text: box.value });
        done();
      } catch (e) {
        wrong.textContent = `${e}`;
        wrong.hidden = false;
        save.disabled = false;
      }
    };
    box.oninput = () => (mine.text = box.value);
    box.onkeydown = (e) => {
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !save.disabled) save.click();
    };
    const cancel = el("button", { onclick: done }, "Cancel");
    const head = make("div", "board-head", el("h3", {}, "Board"), cancel, save);
    undo.start(box);
    return [head, wrong, box, el("p", { className: "weak" }, "Markdown. Seats change it by its ## headings, a section at a time.")];
  }

  function resizes(grip) {
    dragged(grip, () => {
      const was = pane.getBoundingClientRect().width;
      return (m, e) => {
        localStorage.setItem("board-width", Math.round(Math.max(was + e.clientX - m.clientX, LEAST)));
        pane.style.width = `${localStorage.getItem("board-width")}px`;
        window.work?.place?.();
      };
    });
    grip.ondblclick = () => {
      localStorage.removeItem("board-width");
      pane.style.width = `${USUAL}px`;
      window.work?.place?.();
    };
  }

  /// What a seat did to the board, drawn into `line`: opened, it shows the lines that came and went.
  window.boardLine = (line, shown) => {
    const who = make("span", "", shown.name);
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    if (shown.boarded === "refused") {
      line.classList.add("failed");
      line.append(who, ` could not change the board: ${shown.text}`);
      return line;
    }
    const said = make("span", "", who, ` ${shown.text} on the board`);
    if (shown.boarded === "undone") said.append(" · undone");
    const at = () => ({ index: view.lines.indexOf(shown), edition: view.edition });
    const change = make("pre", "change");
    const fold = el("details", { className: "fold" }, el("summary", {}, said), change);
    fold.ontoggle = async () => {
      if (!fold.open || change.childElementCount) return;
      try {
        const rows = await invoke("board_change", at());
        change.replaceChildren(...rows.map(([mark, text]) => make("span", { "+": "came", "-": "went" }[mark] ?? "", `${mark} ${text}\n`)));
      } catch (e) {
        change.textContent = `${e}`;
      }
    };
    line.append(fold);
    if (shown.boarded === "made" && pluginOn("board")) {
      const back = el("button", { className: "plain", title: "Put that section back as it was" }, symbol("lucide/undo-2"), "Undo");
      back.onclick = () => invoke("undo_board", at()).catch(toast);
      line.append(back);
    }
    return line;
  };
})();
