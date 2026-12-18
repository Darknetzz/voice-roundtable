// What every part of the page builds with: elements, icons, the box over the window, the
// notes at its foot, a grip to drag and a strip of tabs. Loaded first; all of it is global.

const $ = (id) => document.getElementById(id);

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

/// Say something went wrong, at the foot of the window, for a few seconds. Said twice, it
/// shows once.
function toast(text) {
  const said = String(text?.message ?? text);
  const area = $("toasts") ?? document.body.appendChild(el("div", { id: "toasts", role: "status" }));
  if ([...area.children].some((note) => note.textContent === said)) return;
  const note = el("div", { className: "toast" }, said);
  note.onclick = () => note.remove();
  area.append(note);
  setTimeout(() => note.remove(), 8000);
}
// What the app refused and nothing else caught is said, not lost.
window.addEventListener?.("unhandledrejection", (e) => toast(e.reason));

/// Drag `grip`: `start` is called with the press and returns what each move of the pointer
/// does, called with the move and the press. A move that returns false ends the drag.
function dragged(grip, start) {
  grip.onpointerdown = (e) => {
    grip.setPointerCapture(e.pointerId);
    const move = start(e);
    grip.onpointermove = (m) => move(m, e) === false && (grip.onpointermove = null);
    grip.onpointerup = () => (grip.onpointermove = grip.onpointerup = null);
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
