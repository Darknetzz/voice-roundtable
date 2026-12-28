// Names of those in the conversation: in their colour, and a click opens their settings. A name may
// come from a scenario or an import: shown as text, never as HTML.

/// Make an element a button that opens a page of the settings.
function opensPage(el, title, page) {
  el.classList.add("seatlink");
  el.role = "button";
  el.tabIndex = 0;
  el.title = title;
  el.onclick = (e) => {
    e.stopPropagation();
    window.settingsOpen(page);
  };
  el.onkeydown = (e) => {
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    el.onclick(e);
  };
  return el;
}

/// A seat's name that opens its page in the conversation's settings.
const opens = (el, name) => opensPage(el, `Settings for ${name}`, `seat:${name}`);

/// Your own name, which opens your page in the app's settings.
const opensYou = (el) => opensPage(el, "Your name, picture and colour", "you");

/// Whether a name is a seat's, here or gone.
const isSeat = (name) => [...view.cast, ...view.absent].some(([seat]) => seat === name);

/// A seat's name on its own, in its colour.
function nameLink(name, colour) {
  const who = opens(make("span", "", name), name);
  who.style.color = rgb(colour);
  return who;
}

/// A text of the app's that begins with a seat's name: the name as a link, then the rest.
const namedFirst = (text, name, colour) => (name && text.startsWith(name) ? [nameLink(name, colour), text.slice(name.length)] : [text]);

/// An @tag. One of a seat, here or gone, or yours is a link; a group's and everyone's are not.
function tag(name, colour) {
  const span = make("span", "tag", `@${name}`);
  if (!colour) return span;
  span.style.color = rgb(colour);
  const is = (other) => tagOf(other).toLowerCase() === name.toLowerCase();
  if (is(view.me[0])) return opensYou(span);
  const seat = [...view.cast, ...view.absent].find(([other]) => is(other));
  return seat ? opens(span, seat[0]) : span;
}

/// The status, with the name it begins with as a link. Drawn again only when it changed: it is read
/// aloud by screen readers, and the name may have the focus.
let statusDrawn = "";
function drawStatus(text) {
  const key = JSON.stringify([text, view.about]);
  if (key === statusDrawn) return;
  statusDrawn = key;
  $("status").replaceChildren(...namedFirst(text, ...(view.about ?? [])));
}
