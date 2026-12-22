// The Markdown plugin's part of the page: a Markdown file drawn as it reads, in the editor's
// preview. A file may come from anywhere, so its text reaches the page only through DOMPurify,
// and what is left is worked on in a document that fetches nothing before it goes in the page.

/// A link's text without its %20s, or null if they are broken.
function mdDecoded(text) {
  try {
    return decodeURIComponent(text);
  } catch (e) {
    return null;
  }
}

/// Where a link or a picture in the file at `file` leads: `{ web }`, `{ slug }` for a heading of
/// its own, `{ path }` inside the project, or null for all else, such as a path out of it.
function mdTarget(file, href) {
  const link = (href ?? "").trim();
  if (/^https?:\/\//i.test(link)) return { web: link };
  if (link.startsWith("#")) return { slug: mdDecoded(link.slice(1)) ?? "" };
  // Another scheme, or a server's name without one.
  if (/^[a-z][a-z0-9+.-]*:/i.test(link) || /^[\\/]{2}/.test(link)) return null;
  const path = mdDecoded(link.replace(/[?#].*$/, ""));
  if (!path || /[\\:\0]/.test(path)) return null;
  const parts = path.startsWith("/") ? [] : folderOf(file).split("/").filter(Boolean);
  for (const part of path.split("/")) {
    if (part === "..") {
      if (!parts.length) return null;
      parts.pop();
    } else if (part && part !== ".") parts.push(part);
  }
  return parts.length ? { path: parts.join("/") } : null;
}

/// What links call a heading, as GitHub has it: a second one of the same text ends in -1.
/// `seen` holds those before it.
function mdSlug(text, seen) {
  const base = text.trim().toLowerCase().replace(/[^\p{L}\p{M}\p{N}\s_-]/gu, "").replace(/\s/g, "-");
  let slug = base;
  for (let n = 1; seen.has(slug); n++) slug = `${base}-${n}`;
  return slug;
}

/// The facts some files start with, between two lines of dashes, and the rest.
function mdParts(text) {
  const [whole, front] = /^---[ \t]*\r?\n(?=[\w"'-]+[ \t]*:)([\s\S]*?)\r?\n(?:---|\.\.\.)[ \t]*(?:\r?\n|$)/.exec(text) ?? ["", ""];
  return { front, body: text.slice(whole.length) };
}

(() => {
  const work = window.work;
  const ID = "markdown";
  const on = () => pluginOn(ID) && pluginOn("workspace");

  // Not the one of messages (`markdown` in app.js): there each line end is a break, in files not.
  const reader = new marked.Marked({
    gfm: true,
    breaks: false,
    // Boxes to tick are inputs, which are not let through.
    renderer: { checkbox: ({ checked }) => (checked ? "☑ " : "☐ ") },
  });
  const CLEAN = {
    USE_PROFILES: { html: true },
    ALLOW_DATA_ATTR: false,
    // As for messages, but for `img`, of which only what it says is used, and what else could
    // fetch something or lead somewhere past the page's one handler of links.
    FORBID_TAGS: ["picture", "source", "track", "video", "audio", "map", "area", "style", "form", "input", "textarea", "select", "button"],
    FORBID_ATTR: ["style", "class", "id", "background", "srcset", "poster"],
  };

  // The projects' pictures by project and path: a promise of each one's blob URL, or null.
  const pictures = new Map();
  const keyOf = (project, path) => `${project}\n${path}`;
  function pictureAt(project, path) {
    const key = keyOf(project, path);
    if (!pictures.has(key)) {
      const url = invoke("plugin", { id: ID, name: "picture", args: { project, path } }).then(
        ({ type, data }) => URL.createObjectURL(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type })),
        () => null,
      );
      pictures.set(key, url);
    }
    return pictures.get(key);
  }
  /// Let go of the pictures `which` picks by project and path. True if there were any.
  function forget(which) {
    let any = false;
    for (const [key, url] of [...pictures]) {
      const [project, path] = key.split("\n");
      if (!which(Number(project), path)) continue;
      any = true;
      pictures.delete(key);
      url.then((u) => u && URL.revokeObjectURL(u));
    }
    return any;
  }

  /// Have a link do something of the page's own, by a click or Enter.
  function leads(link, title, go) {
    link.removeAttribute("href");
    link.setAttribute("role", "link");
    link.tabIndex = 0;
    link.title = title;
    link.onclick = go;
    link.onkeydown = (e) => e.key === "Enter" && go();
  }

  function draw(box, { project, path, text }) {
    const { front, body } = mdParts(text);
    const html = DOMPurify.sanitize(reader.parse(body), CLEAN);
    // A document of its own, where no picture is fetched, until every one is replaced.
    const doc = new DOMParser().parseFromString(html, "text/html");
    const found = [];
    for (const img of doc.querySelectorAll("img")) {
      const target = mdTarget(path, img.getAttribute("src"));
      const alt = img.getAttribute("alt")?.trim() || (target?.path ? leaf(target.path) : "picture");
      if (target?.path) {
        const own = doc.createElement("img");
        own.alt = alt;
        own.title = img.title;
        for (const side of ["width", "height"]) if (/^\d+%?$/.test(img.getAttribute(side) ?? "")) own.setAttribute(side, img.getAttribute(side));
        found.push({ own, key: keyOf(project, target.path), path: target.path });
        img.replaceWith(own);
        continue;
      }
      // On the web: a link to it, or its words alone in a link that is there already.
      const said = doc.createElement(target?.web && !img.closest("a") ? "a" : "span");
      if (said.tagName === "A") said.href = target.web;
      said.textContent = alt;
      img.replaceWith(said);
    }
    const headings = new Map();
    for (const heading of doc.querySelectorAll("h1, h2, h3, h4, h5, h6")) headings.set(mdSlug(heading.textContent, headings), heading);
    for (const link of doc.querySelectorAll("a[href]")) {
      const target = mdTarget(path, link.getAttribute("href"));
      if (target?.web) link.title ||= target.web;
      else if (target?.path) leads(link, target.path, () => work.openFile(project, target.path));
      else if (target?.slug !== undefined) {
        const slug = target.slug.toLowerCase();
        leads(link, `#${slug}`, () => (slug && slug !== "top" ? headings.get(slug)?.scrollIntoView() : box.scrollTo(0, 0)));
      } else link.removeAttribute("href");
    }
    const page = make("div", "text", ...doc.body.childNodes);
    if (front) {
      const facts = make("code");
      facts.textContent = front;
      page.prepend(make("pre", "", facts));
    }
    // A picture already on show moves to its new place, so that nothing jumps while you type.
    const shown = Map.groupBy([...box.querySelectorAll("img")].filter((img) => img.complete && img.src), (img) => img.dataset.key);
    box.replaceChildren(page);
    for (const { own, key, path: at } of found) {
      const old = pictures.has(key) && shown.get(key)?.pop();
      if (old) {
        for (const name of ["alt", "title", "width", "height"]) {
          if (own.hasAttribute(name)) old.setAttribute(name, own.getAttribute(name));
          else old.removeAttribute(name);
        }
        own.replaceWith(old);
        continue;
      }
      own.dataset.key = key;
      const missing = () => own.replaceWith(make("span", "missing", symbol("lucide/image-off"), own.alt));
      own.onerror = missing;
      pictureAt(project, at).then((url) => {
        // Drawn again meanwhile: another has its place.
        if (!own.isConnected) return;
        if (url) own.src = url;
        else missing();
      });
    }
  }

  work.previews.push({ id: ID, on, takes: (language) => language === "Markdown", draw });

  // A picture may be another now, or there at last.
  work.changes.push((changed) => {
    if (forget((project, path) => changed.some(([at, folder]) => at === project && folder === folderOf(path)))) work.repreview();
  });
  work.resets.push(() => forget(() => true));
  work.states.push(() => on() || forget(() => true));
})();
