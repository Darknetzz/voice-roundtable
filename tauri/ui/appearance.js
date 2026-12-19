// How the window looks, from the Appearance settings (`config::Appearance`): the theme as
// `data-theme` on the root, colours of one's own, fonts and spacing as CSS variables. The
// editor reads the variables itself; the terminals are told of a change by an `appearance`
// event on the document. The settings the window started with are in `appearanceAtStart`.

(() => {
  const root = document.documentElement;
  // The colours that may be set by hand (`appearance::COLOURS`).
  const COLOURS = ["accent", "back", "panel", "edge", "text", "weak", "button", "select", "voice", "warn"];
  const set = (name, value) => (value ? root.style.setProperty(name, value) : root.style.removeProperty(name));
  // A font name in a CSS string, then what to fall back on. The app keeps names plain already.
  const font = (name, fallback) => (name ? `"${name.replace(/["\\]/g, "")}", ${fallback}` : "");

  function apply(look) {
    if (!look) return;
    root.dataset.theme = look.theme;
    root.dataset.density = look.density;
    root.dataset.motion = look.reduce_motion ? "reduce" : "";
    const own = look.colours ?? {};
    for (const name of COLOURS) set(`--${name}`, own[name] ? `rgb(${own[name].join(", ")})` : "");
    // The theme cards set their own `--accent`, so one's own reaches them under another name.
    set("--own-accent", own.accent ? `rgb(${own.accent.join(", ")})` : "");
    // An accent of one's own also colours what is picked in a list, unless that is set too.
    if (own.accent && !own.select) set("--select", "color-mix(in srgb, var(--accent) 35%, var(--back))");
    set("--ui-font", font(look.ui_font, "system-ui, sans-serif"));
    set("--message-font", font(look.message_font, "var(--ui-font)"));
    set("--code-font", font(look.code_font, "Consolas, monospace"));
    set("--message-size", `${look.message_size}px`);
    set("--code-size", `${look.code_size}px`);
    set("--leading", String(look.line_spacing / 100));
    set("--message-width", look.message_width ? `${look.message_width}px` : "none");
    document.dispatchEvent(new Event("appearance"));
  }

  window.appearance = apply;
  apply(window.appearanceAtStart);
})();
