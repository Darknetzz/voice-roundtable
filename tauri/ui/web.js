// The Web plugin: a card for each site a seat waits to open. Nothing of the site is asked for before you say yes.

let sitesDrawn = ""; // what the cards were made from

/// Draw them under the messages, again only when they change: a card is not swapped under a click.
function siteCards() {
  const key = JSON.stringify([view.key, view.asks]);
  if (key === sitesDrawn) return;
  sitesDrawn = key;
  $("asks").replaceChildren(...view.asks.map(siteCard));
}

function siteCard([id, [name, colour], site, url]) {
  const who = make("span", "", name);
  if (colour) who.style.color = rgb(colour);
  opens(who, name);
  const say = (choice, label, title) => {
    const button = el("button", { title }, label);
    button.onclick = () => {
      for (const other of row.children) other.disabled = true;
      invoke("answer_site", { id, choice }).catch(toast);
    };
    return button;
  };
  const row = make(
    "div",
    "pick",
    say("now", "Allow", "Every page of this site, while this conversation stays open"),
    say("always", "Always allow", "In every conversation. The list is on the Web plugin's page in the settings"),
    say("no", "No", "The seat goes on without it"),
  );
  return make("div", "line site", make("div", "name", who, " wants to open ", make("strong", "", site)), make("div", "text address", url), row);
}
