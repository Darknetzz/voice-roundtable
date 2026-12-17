// What the page uses of CodeMirror 6, as one global `CM`. Built into
// tauri/ui/vendor/codemirror.js by scripts/editor.ps1: the app's build has no Node.

import { basicSetup } from "codemirror";
import { Decoration, EditorView, drawSelection, keymap, lineNumbers } from "@codemirror/view";
import { Compartment, EditorState } from "@codemirror/state";
import { indentWithTab } from "@codemirror/commands";
import { gotoLine, openSearchPanel } from "@codemirror/search";
import { lintGutter, setDiagnostics } from "@codemirror/lint";
import { HighlightStyle, StreamLanguage, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { tags } from "@lezer/highlight";

import { rust } from "@codemirror/lang-rust";
import { javascript } from "@codemirror/lang-javascript";
import { python } from "@codemirror/lang-python";
import { json } from "@codemirror/lang-json";
import { markdown } from "@codemirror/lang-markdown";
import { html } from "@codemirror/lang-html";
import { css } from "@codemirror/lang-css";
import { yaml } from "@codemirror/lang-yaml";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { powerShell } from "@codemirror/legacy-modes/mode/powershell";
import { shell } from "@codemirror/legacy-modes/mode/shell";
import { dockerFile } from "@codemirror/legacy-modes/mode/dockerfile";
import { diff } from "@codemirror/legacy-modes/mode/diff";
import { c, cpp, csharp, java, kotlin } from "@codemirror/legacy-modes/mode/clike";
import { go } from "@codemirror/legacy-modes/mode/go";
import { standardSQL } from "@codemirror/legacy-modes/mode/sql";
import { xml } from "@codemirror/legacy-modes/mode/xml";
import { properties } from "@codemirror/legacy-modes/mode/properties";
import { lua } from "@codemirror/legacy-modes/mode/lua";
import { ruby } from "@codemirror/legacy-modes/mode/ruby";

const old = (mode) => () => StreamLanguage.define(mode);

// A file's language, by the ending of its name (or the whole name, for files without one).
const BY_ENDING = {
  rs: rust,
  js: javascript,
  mjs: javascript,
  cjs: javascript,
  jsx: () => javascript({ jsx: true }),
  ts: () => javascript({ typescript: true }),
  mts: () => javascript({ typescript: true }),
  tsx: () => javascript({ typescript: true, jsx: true }),
  py: python,
  json: json,
  jsonc: json,
  md: markdown,
  markdown: markdown,
  html: html,
  htm: html,
  vue: html,
  svelte: html,
  css: css,
  yaml: yaml,
  yml: yaml,
  toml: old(toml),
  lock: old(toml),
  ps1: old(powerShell),
  psm1: old(powerShell),
  psd1: old(powerShell),
  sh: old(shell),
  bash: old(shell),
  zsh: old(shell),
  dockerfile: old(dockerFile),
  diff: old(diff),
  patch: old(diff),
  c: old(c),
  h: old(c),
  cpp: old(cpp),
  cc: old(cpp),
  hpp: old(cpp),
  cs: old(csharp),
  java: old(java),
  kt: old(kotlin),
  kts: old(kotlin),
  go: old(go),
  sql: old(standardSQL),
  xml: old(xml),
  svg: old(xml),
  csproj: old(xml),
  ini: old(properties),
  properties: old(properties),
  conf: old(properties),
  gitignore: old(properties),
  lua: old(lua),
  rb: old(ruby),
};

/// The language extension for a file of this name, or nothing for one that is not known.
function language(name) {
  const lower = name.toLowerCase();
  const ending = lower.includes(".") ? lower.slice(lower.lastIndexOf(".") + 1) : lower;
  const made = BY_ENDING[ending];
  return made ? made() : [];
}

export {
  Compartment,
  Decoration,
  EditorState,
  EditorView,
  HighlightStyle,
  basicSetup,
  drawSelection,
  gotoLine,
  indentUnit,
  indentWithTab,
  keymap,
  language,
  lineNumbers,
  lintGutter,
  openSearchPanel,
  setDiagnostics,
  syntaxHighlighting,
  tags,
};
