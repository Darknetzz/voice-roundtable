// What every part of the page builds with: elements, icons, the box over the window, the
// notes at its foot, a list to pick from, a grip to drag and a strip of tabs. Loaded first; all of it is global.

const $ = (id) => document.getElementById(id);

/// The app runs on Linux, not on Windows: said by the app before the page loads.
const LINUX = window.platform === "linux";
/// Where what is deleted goes, and the key with the system's sign on it.
const BIN = LINUX ? "trash" : "recycle bin";
const SUPER = LINUX ? "Super" : "Win";

/// Give an `.icon` element its picture, by the file's name in `icons/`.
function icon(el, name) {
  el.style.maskImage = `url(icons/${name}.svg)`;
}

/// An element with these properties and children. Text given as a child is text, never HTML.
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};
/// The same with only a class to give.
const make = (tag, className, ...children) => el(tag, className ? { className } : {}, ...children);
/// An icon by its name.
const symbol = (name) => {
  const i = el("i", { className: "icon" });
  icon(i, name);
  return i;
};

/// Whether a plugin is on, as the window was last told.
const pluginOn = (id) => !!view?.plugins?.includes(id);

/// A square button with an icon alone: what it does is in its tooltip. A click on it goes no
/// further, so the row it sits in is not picked too.
const squareButton = (face, title, run, disabled = false) => {
  const button = make("button", "square plain", symbol(face));
  button.title = title;
  button.disabled = disabled;
  button.onclick = (e) => {
    e.stopPropagation();
    run();
  };
  return button;
};

/// A small ? that explains what it stands beside: pointing at it or tabbing to it shows the text
/// in a bubble, and a click keeps that open until the next one, a press elsewhere or Esc. `about`
/// names the thing explained; each text is a paragraph. The search reads them off `button.about`.
function help(about, ...texts) {
  const button = el("button", { className: "help", type: "button", ariaLabel: `Help: ${about}`, about: texts.join(" ") }, symbol("lucide/circle-question-mark"));
  let bubble = null;
  let pinned = false;
  let timer = 0;
  const close = () => {
    clearTimeout(timer);
    bubble?.remove();
    bubble = null;
    pinned = false;
    if (helping === close) helping = null;
    button.classList.remove("on");
    button.removeAttribute("aria-describedby");
    removeEventListener("pointerdown", outside, true);
    removeEventListener("keydown", escape, true);
    removeEventListener("blur", close);
  };
  const outside = (e) => !bubble.contains(e.target) && !button.contains(e.target) && close();
  // Esc closes the bubble alone: the page's own Esc would close the settings too.
  const escape = (e) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopImmediatePropagation();
    close();
  };
  // Beside the button, inside the window, for as long as the button is there to be seen: the page
  // under it scrolls and is drawn again.
  const follow = () => {
    if (!bubble) return;
    const box = button.getBoundingClientRect();
    const page = button.closest("#page")?.getBoundingClientRect();
    if (!button.isConnected || !button.offsetParent || (page && (box.bottom < page.top || box.top > page.bottom))) return close();
    const below = innerHeight - box.bottom - 14;
    const above = box.top - 14;
    const under = bubble.scrollHeight <= below || below >= above;
    bubble.style.maxHeight = `${under ? below : above}px`;
    bubble.style.left = `${Math.max(8, Math.min(box.left - 12, innerWidth - bubble.offsetWidth - 8))}px`;
    bubble.style.top = `${under ? box.bottom + 6 : box.top - 6 - bubble.offsetHeight}px`;
    requestAnimationFrame(follow);
  };
  const open = () => {
    clearTimeout(timer);
    if (bubble) return;
    helping?.();
    helping = close;
    bubble = el("div", { className: "help-bubble", id: "help-bubble", role: "tooltip" }, ...texts.map((text) => el("p", {}, text)));
    bubble.onpointerenter = () => clearTimeout(timer);
    bubble.onpointerleave = leave;
    document.body.append(bubble);
    button.classList.add("on");
    button.setAttribute("aria-describedby", "help-bubble");
    addEventListener("pointerdown", outside, true);
    addEventListener("keydown", escape, true);
    addEventListener("blur", close);
    follow();
  };
  const soon = (what, ms) => {
    clearTimeout(timer);
    timer = setTimeout(what, ms);
  };
  // Time to cross the gap to the bubble.
  const leave = () => (pinned ? null : soon(() => button.matches(":focus-visible") || close(), 150));
  button.onpointerenter = () => soon(() => button.isConnected && open(), 150);
  button.onpointerleave = leave;
  button.onfocus = () => button.matches(":focus-visible") && open();
  button.onblur = () => pinned || bubble?.matches(":hover") || close();
  // In a summary a click would fold its box too.
  button.onclick = (e) => {
    e.preventDefault();
    if (pinned) return close();
    open();
    pinned = true;
  };
  return button;
}
let helping = null; // closes the bubble on show

/// The start of `text` in a bubble while the pointer or the keyboard is on `button`: beside the
/// menu it is in, else under or over it. The pointer goes through the bubble, so it is never in the way.
function peek(button, text) {
  const words = text.trim();
  if (!words) return;
  let bubble = null;
  let timer = 0;
  const close = () => {
    clearTimeout(timer);
    bubble?.remove();
    bubble = null;
    if (peeking === close) peeking = null;
  };
  // Closed with the button, which goes as its menu closes or its page is drawn again.
  const follow = () => {
    if (!bubble) return;
    if (!button.isConnected || !button.offsetParent) return close();
    const box = button.getBoundingClientRect();
    const menu = button.closest("#menu, .adder-menu");
    let left = box.left;
    let top = box.top;
    if (menu) {
      const open = [menu, ...menu.querySelectorAll(".submenu")].map((part) => part.getBoundingClientRect()).filter((part) => part.width);
      const from = Math.min(...open.map((part) => part.left)) - 6;
      const to = Math.max(...open.map((part) => part.right)) + 6;
      const room = innerWidth - to - 8;
      const right = room >= 340 || room >= from - 8;
      bubble.style.maxWidth = `${Math.max(160, Math.min(340, right ? room : from - 8))}px`;
      left = right ? to : from - bubble.offsetWidth;
    } else {
      const under = box.bottom + 6 + bubble.offsetHeight <= innerHeight - 8;
      top = under ? box.bottom + 6 : box.top - 6 - bubble.offsetHeight;
    }
    bubble.style.left = `${Math.max(8, Math.min(left, innerWidth - bubble.offsetWidth - 8))}px`;
    bubble.style.top = `${Math.max(8, Math.min(top, innerHeight - bubble.offsetHeight - 8))}px`;
    requestAnimationFrame(follow);
  };
  const open = () => {
    peeking?.();
    if (!button.isConnected) return;
    peeking = close;
    bubble = el("div", { className: "help-bubble peek", role: "tooltip" }, el("p", {}, words.length > 1000 ? `${words.slice(0, 1000)}…` : words));
    document.body.append(bubble);
    follow();
  };
  button.addEventListener("pointerenter", () => {
    clearTimeout(timer);
    timer = setTimeout(open, 250);
  });
  button.addEventListener("pointerleave", close);
  button.addEventListener("pointerdown", close);
  button.addEventListener("focus", () => button.matches(":focus-visible") && open());
  button.addEventListener("blur", close);
}
let peeking = null; // closes the kept text on show

/// Add a seat: a button that opens a list of what can be added, each with its agent's icon.
/// A native select draws no pictures. Options are [value, text, icon, colour?, words?, kept?];
/// one with the value null is a heading, and `kept` is a text shown while it is pointed at
/// (`peek`). With `find`, a search box on top keeps the options whose text or words hold what is
/// typed, and the headings over them. `now` says which value is the one picked already, for a list
/// that has one (`picker`). With `many`, any number can be picked and the list stays open: `has`
/// says whether a value is picked, `face` draws one from its text.
function adder(options, pick, full, title, find = false, now = null, many = null) {
  const empty = !options.length;
  const button = el("button", { className: "adder", disabled: full || empty, title });
  button.append(symbol("plus"), el("span", {}, empty ? "Nothing to add" : "Choose…"), symbol("chevron-down"));
  button.setAttribute("aria-haspopup", "listbox");
  button.onclick = listUnder(button, () => options, pick, find, now, many);
  button.onkeydown = (e) => {
    if (e.key !== "ArrowDown" || button.ariaExpanded === "true") return;
    e.preventDefault();
    button.onclick();
  };
  return button;
}

/// The list itself: gives back what opens it under `button`, or closes it. `given` says what is in
/// it, asked each time, as `adder` has it, with a colour for the text last. `closed` is told when it goes.
function listUnder(button, given, pick, find = false, now = null, many = null, closed = null) {
  let menu = null;
  const close = () => {
    if (!menu) return;
    menu.remove();
    menu = null;
    button.setAttribute("aria-expanded", "false");
    removeEventListener("pointerdown", outside, true);
    removeEventListener("blur", close);
    closed?.();
  };
  const outside = (e) => menu && !menu.contains(e.target) && !button.contains(e.target) && close();
  const choose = (value, item) => {
    if (!many) close();
    pick(value);
    if (many) item.ariaSelected = `${many.has(value)}`;
  };
  return () => {
    if (menu) return close();
    menu = el("div", { className: "adder-menu", role: "listbox", tabIndex: -1 });
    if (many) menu.ariaMultiSelectable = "true";
    let search = null;
    if (find) {
      search = el("input", { type: "search", className: "find", placeholder: "Search", spellcheck: false });
      search.oninput = () => {
        const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
        let head = null;
        let under = 0;
        const settle = () => head && (head.hidden = !under);
        for (const row of menu.querySelectorAll(".adder-item, .adder-head")) {
          if (row.classList.contains("adder-head")) {
            settle();
            [head, under] = [row, 0];
            continue;
          }
          row.hidden = !words.every((word) => row.dataset.hay.includes(word));
          if (!row.hidden) under++;
        }
        settle();
      };
      search.onkeydown = (e) => {
        if (e.key !== "Enter") return;
        e.preventDefault();
        menu.querySelector(".adder-item:not([hidden])")?.click();
      };
      menu.append(search);
    }
    for (const [value, text, agent, colour, words = "", kept = "", tint = ""] of given()) {
      if (value === null) {
        menu.append(el("div", { className: "adder-head" }, text));
        continue;
      }
      const item = el("div", { className: "adder-item", role: "option", tabIndex: -1 }, ...(many ? [symbol("check")] : agent ? [symbol(agent)] : []), many ? many.face(text) : text);
      if (now) item.ariaSelected = `${value === now()}`;
      if (many) item.ariaSelected = `${many.has(value)}`;
      item.dataset.hay = `${text}\n${words}`.toLowerCase();
      if (colour) item.querySelector("i")?.style.setProperty("color", rgb(colour));
      if (tint) item.style.color = tint;
      if (kept) peek(item, kept);
      item.onclick = () => choose(value, item);
      item.onkeydown = (e) => {
        if (e.key !== "Enter" && !(many && e.key === " ")) return;
        e.preventDefault();
        choose(value, item);
      };
      menu.append(item);
    }
    menu.onkeydown = (e) => {
      const items = [...menu.querySelectorAll(".find, .adder-item:not([hidden])")];
      const at = items.indexOf(document.activeElement);
      // Esc closes the menu alone: the page's own Esc would close the settings too.
      if (e.key === "Escape") (e.stopPropagation(), close(), button.focus());
      // Tab goes on from the button, not from the end of the page, where the list is.
      else if (e.key === "Tab") (close(), button.focus());
      else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const step = e.key === "ArrowDown" ? 1 : -1;
        items[(at + step + items.length) % items.length].focus();
      }
    };
    // Fixed to the window, so a scrolling page cannot cut it off; above the button if there is
    // more room there.
    const box = button.getBoundingClientRect();
    const below = innerHeight - box.bottom - 8;
    const above = box.top - 8;
    Object.assign(menu.style, { left: `${box.left}px`, minWidth: `${box.width}px` });
    if (below >= 240 || below >= above) {
      Object.assign(menu.style, { top: `${box.bottom + 2}px`, maxHeight: `${below}px` });
    } else {
      Object.assign(menu.style, { bottom: `${innerHeight - box.top + 2}px`, maxHeight: `${above}px` });
    }
    document.body.append(menu);
    // One that would reach past the window's right edge is moved in from it.
    menu.style.left = `${Math.max(8, Math.min(box.left, innerWidth - menu.offsetWidth - 8))}px`;
    button.setAttribute("aria-expanded", "true");
    addEventListener("pointerdown", outside, true);
    addEventListener("blur", close);
    // The page is redrawn and the settings closed under it: the list goes with its button.
    const watch = () => menu && (button.isConnected && button.offsetParent ? requestAnimationFrame(watch) : close());
    requestAnimationFrame(watch);
    (search ?? menu.querySelector('[aria-selected="true"]') ?? menu.querySelector(".adder-item"))?.focus();
  };
}

/// Every select opens the app's own list: the system's is drawn by the web view, on Linux in GTK's
/// colours, which no style reaches. The select stays what holds the value and tells of a change.
const selectLists = new WeakMap(); // what opens or closes each one's list
let selecting = null; // the select whose list is open
function selectOptions(select) {
  const row = (option) => [option.index, option.textContent, null, null, "", "", option.style.color];
  return [...select.children].flatMap((each) => (each.tagName === "OPTGROUP" ? [[null, each.label], ...[...each.children].map(row)] : [row(each)]));
}
function selectList(e) {
  const select = e.target.closest?.("select");
  if (!select || select.disabled) return;
  e.preventDefault();
  if (!select.options.length) return select.focus();
  if (!selectLists.has(select)) {
    const pick = (index) => {
      if (index === select.selectedIndex) return;
      select.selectedIndex = index;
      for (const name of ["input", "change"]) select.dispatchEvent(new Event(name, { bubbles: true }));
    };
    // The focus goes back to it, so that what waits for it to be left (`busy` in settings.js) hears of that.
    const closed = () => ((selecting = null), select.focus({ preventScroll: true }));
    selectLists.set(select, listUnder(select, () => selectOptions(select), pick, select.options.length > 10, () => select.selectedIndex, null, closed));
  }
  selecting = select;
  selectLists.get(select)();
}
document.addEventListener?.("mousedown", (e) => e.button === 0 && selectList(e), true);
document.addEventListener?.("keydown", (e) => {
  if (e.target.tagName !== "SELECT" || e.ctrlKey || e.metaKey) return;
  if (["Enter", " ", "ArrowDown", "ArrowUp", "F4"].includes(e.key)) selectList(e);
});

/// The same list to pick one of: the button shows the one picked, with its icon in its colour.
/// Gives back the button and its `value`, which may be set; `changed` is told when the user picks.
function picker(options, value, title, changed) {
  const find = options.length > 10;
  const button = adder(options, (to) => ((picked.value = to), button.focus(), changed(to)), false, title, find, () => value);
  const draw = () => {
    const [, text, face, colour] = options.find(([one]) => one === value) ?? [null, "Choose…"];
    const mark = face ? [symbol(face)] : [];
    if (colour) mark[0]?.style.setProperty("color", rgb(colour));
    button.replaceChildren(...mark, el("span", {}, text), symbol("chevron-down"));
    button.ariaLabel = `${title}: ${text}`;
  };
  const picked = {
    button,
    get value() {
      return value;
    },
    set value(to) {
      value = to;
      draw();
    },
  };
  draw();
  return picked;
}

/// What a scenario's character may be, for a `picker`: its gender as the app has it, or not said.
const GENDERS = [["", "Any", "lucide/venus-and-mars"], ["woman", "Woman", "lucide/venus"], ["man", "Man", "lucide/mars"]];

/// A path's folder and its last name, with `/` between the parts.
const folderOf = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
const leaf = (path) => path.slice(path.lastIndexOf("/") + 1);

/// A name as names are told apart: its letters and digits, in lower case.
const plainOf = (text) => (text ?? "").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
/// "1 error", "3 errors".
const plural = (n, word, many = `${word}s`) => `${n} ${n === 1 ? word : many}`;

// The box over the window (`#ask`), one at a time. Put away, the focus goes back to where it
// was when the box opened.
let askedFrom = null;

/// Show `content` over the window. A click beside it puts it away, and Tab stays inside it.
function overlay(content, className = "") {
  unask();
  askedFrom = document.activeElement;
  const box = el("div", { id: "ask", className, role: "dialog", ariaModal: "true" }, content);
  // Braces: a handler that returns false cancels the press, and no list opens or field gets the focus.
  box.onpointerdown = (e) => {
    if (e.target === box) unask();
  };
  box.onclick = (e) => e.stopPropagation();
  box.onkeydown = (e) => {
    if (e.key !== "Tab") return;
    const stops = [...box.querySelectorAll("button, input, select, textarea, [tabindex]")].filter(
      (stop) => !stop.disabled && !stop.hidden && stop.tabIndex >= 0,
    );
    if (!stops.length) return;
    const [first, last] = [stops[0], stops[stops.length - 1]];
    const out = !box.contains(document.activeElement);
    if (e.shiftKey ? out || document.activeElement === first : out || document.activeElement === last) {
      e.preventDefault();
      (e.shiftKey ? last : first).focus();
    }
  };
  document.body.append(box);
  return box;
}

/// Put the box away. True if one was open.
function unask() {
  const box = $("ask");
  if (!box) return false;
  box.remove();
  if (askedFrom?.isConnected) askedFrom.focus();
  askedFrom = null;
  return true;
}

/// A question with buttons, each `[label, what it does, whether it is the dangerous one]`.
/// The last button is the one Enter presses.
function ask(text, buttons) {
  const row = make("div", "buttons");
  for (const [label, run, danger] of buttons) {
    const button = make("button", danger ? "danger" : "", label);
    button.onclick = () => {
      unask();
      run?.();
    };
    row.append(button);
  }
  overlay(make("section", "", make("p", "", text), row));
  row.lastElementChild.focus();
}

/// Ask before something is deleted: every deletion that asks does it here. Enter keeps it.
const askDelete = (text, run, label = "Delete") => ask(text, [[label, run, true], ["Keep it"]]);

/// Say something went wrong, at the foot of the window, for a few seconds. Said twice, it
/// shows once. A click closes it, and does `act` if there is one.
function toast(text, act) {
  const said = String(text?.message ?? text);
  const area = $("toasts") ?? document.body.appendChild(el("div", { id: "toasts", role: "status" }));
  if ([...area.children].some((note) => note.textContent === said)) return;
  const note = el("div", { className: "toast" }, said);
  note.onclick = () => (note.remove(), act?.());
  area.append(note);
  setTimeout(() => note.remove(), 8000);
}
// What the app refused and nothing else caught is said, not lost.
window.addEventListener?.("unhandledrejection", (e) => toast(e.reason));

/// Open a link in the browser. One a model gave no web address, such as `about:blank`, has lost it to DOMPurify or
/// leads into the app: that is said, or the click would seem not to work.
function followLink(link) {
  if (!/^https?:\/\//i.test(link.getAttribute("href") ?? "")) return toast("That link has no web address to open");
  invoke("open_link", { url: link.href }).catch(toast);
}

/// Drag `grip`: `start` is called with the press and returns what each move of the pointer
/// does, called with the move and the press. A move that returns false ends the drag.
function dragged(grip, start) {
  // Else the press selects text, or drags along what is selected, which ends the drag halfway.
  grip.onmousedown = (e) => e.preventDefault();
  grip.onpointerdown = (e) => {
    grip.setPointerCapture(e.pointerId);
    grip.classList.add("dragging");
    const move = start(e);
    const end = () => {
      grip.onpointermove = null;
      grip.classList.remove("dragging");
    };
    grip.onpointermove = (m) => move(m, e) === false && end();
    // However it ends: let go, or taken away.
    grip.onlostpointercapture = end;
  };
}

/// A strip of tabs, each `{ name, title, on, classes, face }` with `face` the element before
/// its name. A click shows one; its ×, a middle click or Delete closes it.
function tabStrip(tabs, { show, close, shut }) {
  const strip = make("div", "strip");
  tabs.forEach((tab, i) => {
    const x = make("i", "icon shut");
    icon(x, "x");
    x.title = shut;
    x.onclick = (e) => {
      e.stopPropagation();
      close(i);
    };
    const button = make("button", ["tab", tab.on && "on", ...(tab.classes ?? [])].filter(Boolean).join(" "));
    button.append(tab.face, make("span", "", tab.name), x);
    button.title = tab.title;
    button.onclick = () => show(i);
    button.onauxclick = (e) => e.button === 1 && close(i);
    button.onkeydown = (e) => {
      if (e.key === "Delete") close(i);
    };
    strip.append(button);
  });
  return strip;
}
