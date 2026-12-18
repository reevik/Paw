// Paw's Editor plugin: a text file in a tab beside your agent, edited with
// CodeMirror 6. A page plugin (docs/plugin-tools.md): Paw serves this page in a
// sandboxed frame and hands it the file it opened (/open notes.md, or a text
// file from the File Browser). ctx.readText() and ctx.saveText() reach only
// that file; nothing here touches the network or other files.
//
// ⌘S saves. A file changed on disk while open is reloaded when there's
// nothing unsaved, else the tab says so and offers Reload. Unsaved text is
// kept with the tab (up to ~48 KB), so quitting Paw doesn't lose it.
// Paw Agent beside the tab may ask what it shows (the `shown` tool).

import { EditorState, Compartment } from "@codemirror/state";
import {
  EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, dropCursor,
  rectangularSelection, crosshairCursor, highlightSpecialChars,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { searchKeymap, highlightSelectionMatches, search } from "@codemirror/search";
import {
  syntaxHighlighting, HighlightStyle, indentOnInput, bracketMatching, foldGutter, foldKeymap, StreamLanguage, indentUnit,
} from "@codemirror/language";
import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { tags as t } from "@lezer/highlight";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { markdown } from "@codemirror/lang-markdown";
import { html } from "@codemirror/lang-html";
import { css } from "@codemirror/lang-css";
import { python } from "@codemirror/lang-python";
import { rust } from "@codemirror/lang-rust";
import { yaml } from "@codemirror/lang-yaml";
import { xml } from "@codemirror/lang-xml";
import { sql } from "@codemirror/lang-sql";
import { go } from "@codemirror/lang-go";
import { java } from "@codemirror/lang-java";
import { cpp } from "@codemirror/lang-cpp";
import { shell } from "@codemirror/legacy-modes/mode/shell";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { dockerFile } from "@codemirror/legacy-modes/mode/dockerfile";
import { swift } from "@codemirror/legacy-modes/mode/swift";
import { ruby } from "@codemirror/legacy-modes/mode/ruby";
import { lua } from "@codemirror/legacy-modes/mode/lua";
import { diff } from "@codemirror/legacy-modes/mode/diff";
import { properties } from "@codemirror/legacy-modes/mode/properties";
import { kotlin, csharp, scala, objectiveC } from "@codemirror/legacy-modes/mode/clike";

// ---------- words (English, German, Turkish) ----------

const WORDS = {
  de: {
    "Save": "Sichern", "Save anyway": "Trotzdem sichern", "Reload": "Neu laden",
    "Save (⌘S)": "Sichern (⌘S)", "Overwrite the file on disk with what's here": "Die Datei auf der Festplatte mit dem hier überschreiben",
    "Read it again from disk (what's unsaved here goes)": "Erneut von der Festplatte lesen (Ungesichertes hier geht verloren)",
    "Ln {line}, Col {col}": "Z. {line}, Sp. {col}", "read-only": "schreibgeschützt", "Plain text": "Text",
    "Saved": "Gesichert", "Saving…": "Wird gesichert…", "Couldn't save: {why}": "Konnte nicht sichern: {why}",
    "It changed on disk since it was opened. Save anyway, or Reload?": "Die Datei hat sich seit dem Öffnen auf der Festplatte geändert. Trotzdem sichern oder neu laden?",
    "Reloaded: it changed on disk": "Neu geladen: die Datei hat sich auf der Festplatte geändert",
    "It changed on disk. Reload, or save to overwrite it.": "Sie hat sich auf der Festplatte geändert. Neu laden oder sichern, um sie zu überschreiben.",
    "Unsaved changes from before are back. The file changed on disk since.": "Ungesicherte Änderungen von vorher sind zurück. Die Datei hat sich seitdem auf der Festplatte geändert.",
    "Unsaved changes from before are back.": "Ungesicherte Änderungen von vorher sind zurück.",
    "Couldn't open it: {why}": "Konnte sie nicht öffnen: {why}", "No file is open in this tab.": "In diesem Tab ist keine Datei geöffnet.",
    "Loading…": "Wird geladen…",
    // CodeMirror's own words
    "Find": "Suchen", "Replace": "Ersetzen", "next": "weiter", "previous": "zurück", "all": "alle", "match case": "Groß/klein",
    "regexp": "Regex", "by word": "ganzes Wort", "replace": "ersetzen", "replace all": "alle ersetzen", "close": "schließen",
    "Go to line": "Gehe zu Zeile", "go": "los", "Folded lines": "Eingeklappte Zeilen", "Unfolded lines": "Ausgeklappte Zeilen",
    "to": "bis", "folded code": "eingeklappter Code", "unfold": "ausklappen", "Fold line": "Zeile einklappen", "Unfold line": "Zeile ausklappen",
    "current match": "aktueller Treffer", "on line": "in Zeile", "replaced match on line $": "Treffer in Zeile $ ersetzt",
    "replaced $ matches": "$ Treffer ersetzt", "Selection deleted": "Auswahl gelöscht",
  },
  tr: {
    "Save": "Kaydet", "Save anyway": "Yine de kaydet", "Reload": "Yeniden yükle",
    "Save (⌘S)": "Kaydet (⌘S)", "Overwrite the file on disk with what's here": "Diskteki dosyanın üzerine buradakini yaz",
    "Read it again from disk (what's unsaved here goes)": "Diskten yeniden oku (burada kaydedilmemiş olan gider)",
    "Ln {line}, Col {col}": "Sat. {line}, Süt. {col}", "read-only": "salt okunur", "Plain text": "Düz metin",
    "Saved": "Kaydedildi", "Saving…": "Kaydediliyor…", "Couldn't save: {why}": "Kaydedilemedi: {why}",
    "It changed on disk since it was opened. Save anyway, or Reload?": "Açıldığından beri diskte değişti. Yine de kaydedilsin mi, yoksa yeniden mi yüklensin?",
    "Reloaded: it changed on disk": "Yeniden yüklendi: diskte değişti",
    "It changed on disk. Reload, or save to overwrite it.": "Diskte değişti. Yeniden yükle ya da üzerine yazmak için kaydet.",
    "Unsaved changes from before are back. The file changed on disk since.": "Önceki kaydedilmemiş değişiklikler geri geldi. Dosya o zamandan beri diskte değişti.",
    "Unsaved changes from before are back.": "Önceki kaydedilmemiş değişiklikler geri geldi.",
    "Couldn't open it: {why}": "Açılamadı: {why}", "No file is open in this tab.": "Bu sekmede açık dosya yok.",
    "Loading…": "Yükleniyor…",
    "Find": "Bul", "Replace": "Değiştir", "next": "sonraki", "previous": "önceki", "all": "tümü", "match case": "büyük/küçük harf",
    "regexp": "düzenli ifade", "by word": "tam kelime", "replace": "değiştir", "replace all": "tümünü değiştir", "close": "kapat",
    "Go to line": "Satıra git", "go": "git", "Folded lines": "Katlanmış satırlar", "Unfolded lines": "Açılmış satırlar",
    "to": "ile", "folded code": "katlanmış kod", "unfold": "aç", "Fold line": "Satırı katla", "Unfold line": "Satırı aç",
    "current match": "geçerli eşleşme", "on line": "satırda", "replaced match on line $": "$. satırdaki eşleşme değiştirildi",
    "replaced $ matches": "$ eşleşme değiştirildi", "Selection deleted": "Seçim silindi",
  },
};
const dict = WORDS[paw.language] || {};
const tr = (s, vars) => String(dict[s] || s).replace(/\{(\w+)\}/g, (_, k) => (vars && k in vars ? vars[k] : `{${k}}`));

// ---------- languages, by file name ----------

const legacy = (mode, name) => ({ name, ext: () => StreamLanguage.define(mode) });
const LANGS = [
  { name: "JavaScript", test: /\.(m|c)?js$/i, ext: () => javascript() },
  { name: "JSX", test: /\.jsx$/i, ext: () => javascript({ jsx: true }) },
  { name: "TypeScript", test: /\.(m|c)?ts$/i, ext: () => javascript({ typescript: true }) },
  { name: "TSX", test: /\.tsx$/i, ext: () => javascript({ jsx: true, typescript: true }) },
  { name: "JSON", test: /\.(json|jsonc|json5|webmanifest)$|^\.?(babelrc|eslintrc|prettierrc)$/i, ext: () => json() },
  { name: "Markdown", test: /\.(md|markdown|mdx|mdown)$/i, ext: () => markdown() },
  { name: "HTML", test: /\.(html?|xhtml|vue|svelte)$/i, ext: () => html() },
  { name: "CSS", test: /\.(css|scss|less)$/i, ext: () => css() },
  { name: "Python", test: /\.(py|pyw|pyi)$|^(SConstruct|SConscript)$/i, ext: () => python() },
  { name: "Rust", test: /\.rs$/i, ext: () => rust() },
  { name: "YAML", test: /\.(ya?ml)$/i, ext: () => yaml() },
  { name: "XML", test: /\.(xml|svg|plist|xsl|xsd|csproj|storyboard|xib)$/i, ext: () => xml() },
  { name: "SQL", test: /\.sql$/i, ext: () => sql() },
  { name: "Go", test: /\.go$/i, ext: () => go() },
  { name: "Java", test: /\.java$/i, ext: () => java() },
  { name: "C/C++", test: /\.(c|h|cc|cpp|cxx|hpp|hh|hxx|ino|m|mm)$/i, ext: () => cpp() },
  { ...legacy(shell, "Shell"), test: /\.(sh|bash|zsh|fish|command)$|^\.?(bashrc|zshrc|zprofile|bash_profile|profile|zshenv|envrc)$/i },
  { ...legacy(toml, "TOML"), test: /\.toml$|^(Cargo\.lock|Pipfile)$/i },
  { ...legacy(dockerFile, "Dockerfile"), test: /^(Dockerfile|Containerfile)(\..*)?$|\.dockerfile$/i },
  { ...legacy(swift, "Swift"), test: /\.swift$/i },
  { ...legacy(ruby, "Ruby"), test: /\.(rb|rake|gemspec)$|^(Gemfile|Rakefile|Podfile|Brewfile)$/i },
  { ...legacy(lua, "Lua"), test: /\.lua$/i },
  { ...legacy(diff, "Diff"), test: /\.(diff|patch)$/i },
  { ...legacy(properties, "Properties"), test: /\.(ini|cfg|conf|properties|env|editorconfig|gitconfig)$|^\.(env(\..*)?|gitconfig|editorconfig|npmrc)$/i },
  { ...legacy(kotlin, "Kotlin"), test: /\.kts?$/i },
  { ...legacy(csharp, "C#"), test: /\.cs$/i },
  { ...legacy(scala, "Scala"), test: /\.(scala|sc|sbt)$/i },
  { ...legacy(objectiveC, "Objective-C"), test: /\.objc$/i },
];
const languageOf = (name) => LANGS.find((l) => l.test.test(name || "")) || null;

// ---------- the look: Paw's terminal colors and font ----------

function lookOf(theme) {
  const th = theme || {};
  const fg = th.fg || "#e4e4e7", dim = th.dim || "#7d7d86", accent = th.accent || "#7dcfff";
  const dark = th.dark !== false;
  const view = EditorView.theme({
    "&": { color: fg, backgroundColor: "transparent", height: "100%", fontSize: `${th.size || 13}px` },
    ".cm-scroller": { fontFamily: th.mono || "ui-monospace, monospace", lineHeight: "1.5" },
    ".cm-content": { caretColor: accent, padding: "6px 0" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: accent, borderLeftWidth: "2px" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": { backgroundColor: th.selection || "rgba(125,207,255,.3)" },
    ".cm-gutters": { backgroundColor: "transparent", color: dim, border: "none" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: fg },
    ".cm-activeLine": { backgroundColor: dark ? "rgba(255,255,255,0.035)" : "rgba(0,0,0,0.035)" },
    ".cm-selectionMatch": { backgroundColor: dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.07)" },
    ".cm-matchingBracket, .cm-nonmatchingBracket": { backgroundColor: "transparent", outline: `1px solid ${dim}` },
    ".cm-searchMatch": { backgroundColor: dark ? "rgba(224,175,104,0.25)" : "rgba(224,175,104,0.35)", outline: "none" },
    ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: dark ? "rgba(224,175,104,0.55)" : "rgba(224,175,104,0.6)" },
    ".cm-panels": { backgroundColor: th.bg || (dark ? "#101014" : "#fff"), color: fg, borderColor: th.border || "rgba(127,127,127,.2)" },
    ".cm-panels input, .cm-panels button": { font: "inherit", color: fg },
    ".cm-textfield": { backgroundColor: "transparent", border: `1px solid ${th.border || "rgba(127,127,127,.3)"}`, borderRadius: "4px" },
    ".cm-button": { backgroundImage: "none", backgroundColor: "transparent", border: `1px solid ${th.border || "rgba(127,127,127,.3)"}`, borderRadius: "4px" },
    ".cm-foldPlaceholder": { backgroundColor: "transparent", border: `1px solid ${dim}`, color: dim },
    ".cm-tooltip": { backgroundColor: th.bg || "#101014", border: `1px solid ${th.border || "rgba(127,127,127,.3)"}` },
  }, { dark });
  const highlight = HighlightStyle.define([
    { tag: [t.keyword, t.operatorKeyword, t.modifier, t.controlKeyword, t.definitionKeyword, t.moduleKeyword], color: th.purple || "#bb9af7" },
    { tag: [t.string, t.special(t.string), t.regexp, t.character], color: th.green || "#9ece6a" },
    { tag: [t.number, t.bool, t.null, t.atom, t.constant(t.name)], color: th.yellow || "#e0af68" },
    { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: dim, fontStyle: "italic" },
    { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName], color: accent },
    { tag: [t.typeName, t.className, t.namespace, t.tagName], color: th.red || "#f7768e" },
    { tag: [t.attributeName, t.propertyName, t.labelName], color: fg },
    { tag: [t.heading, t.strong], fontWeight: "bold", color: th.strong || fg },
    { tag: t.heading1, fontSize: "1.15em" },
    { tag: t.emphasis, fontStyle: "italic" },
    { tag: t.strikethrough, textDecoration: "line-through" },
    { tag: [t.link, t.url], color: accent, textDecoration: "underline" },
    { tag: [t.meta, t.processingInstruction, t.annotation], color: dim },
    { tag: t.invalid, color: th.red || "#f7768e" },
    { tag: [t.inserted], color: th.green || "#9ece6a" },
    { tag: [t.deleted], color: th.red || "#f7768e" },
  ]);
  return [view, syntaxHighlighting(highlight)];
}

// ---------- the tab ----------

const DRAFT_MAX = 48 * 1024; // unsaved text kept with the tab (its state holds 64 KB)
const POLL_MS = 2000;

paw.tab("editor", {}, (ctx) => {
  const root = document.getElementById("editor");
  const look = new Compartment(), lang = new Compartment(), readonly = new Compartment(), lineSep = new Compartment();
  let view = null;
  let file = null;          // what reading it said: { path, name, modified, size, readonly }
  let saved = null;         // the document as last read or saved
  let language = null;
  let changedOnDisk = false, conflict = false, shown = true, saving = false;
  let note = "";            // a passing message in the status line
  let draftTimer = 0, noteTimer = 0;

  const unsaved = () => !!(view && saved && !view.state.doc.eq(saved));

  function status() {
    if (!view) return;
    const head = view.state.selection.main.head, line = view.state.doc.lineAt(head);
    const parts = [tr("Ln {line}, Col {col}", { line: line.number, col: head - line.from + 1 }), language ? language.name : tr("Plain text")];
    if (view.state.lineBreak === "\r\n") parts.push("CRLF");
    if (file && file.readonly) parts.push(tr("read-only"));
    if (note) parts.push(note);
    ctx.setStatus(parts.join(" · "));
  }
  function say(text, ms = 4000) {
    note = text;
    clearTimeout(noteTimer);
    if (ms) noteTimer = setTimeout(() => { note = ""; status(); }, ms);
    status();
  }
  function actions() {
    const dirty = unsaved();
    const list = [];
    if (conflict || changedOnDisk) list.push({ id: "reload", label: tr("Reload"), title: tr("Read it again from disk (what's unsaved here goes)") });
    if (conflict) list.push({ id: "force", label: tr("Save anyway"), title: tr("Overwrite the file on disk with what's here") });
    else list.push({ id: "save", label: tr("Save"), title: tr("Save (⌘S)"), primary: dirty, disabled: !dirty || saving || !!(file && file.readonly) });
    ctx.setActions(list);
  }
  function changed() {
    ctx.setUnsaved(unsaved());
    actions();
    // Unsaved text goes with the tab, so a restart brings it back.
    clearTimeout(draftTimer);
    draftTimer = setTimeout(() => {
      const dirty = unsaved(), text = dirty ? view.state.doc.toString() : null;
      ctx.setState({ draft: text && text.length <= DRAFT_MAX ? text : null, base: file ? file.modified : null });
    }, 600);
  }

  function extensions(text, name, ro) {
    language = languageOf(name);
    return [
      lineNumbers(), highlightActiveLineGutter(), highlightSpecialChars(), history(), foldGutter(), drawSelection(), dropCursor(),
      EditorState.allowMultipleSelections.of(true), indentOnInput(), bracketMatching(), closeBrackets(), rectangularSelection(),
      crosshairCursor(), highlightActiveLine(), highlightSelectionMatches(), search({ top: true }),
      EditorState.phrases.of(dict),
      indentUnit.of(/^\t/m.test(text) ? "\t" : "  "),
      lineSep.of(EditorState.lineSeparator.of(text.includes("\r\n") ? "\r\n" : "\n")),
      look.of(lookOf(ctx.theme)),
      lang.of(language ? language.ext() : []),
      readonly.of([EditorState.readOnly.of(!!ro), EditorView.editable.of(!ro)]),
      keymap.of([
        { key: "Mod-s", preventDefault: true, run: () => { save(false); return true; } },
        ...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...foldKeymap, indentWithTab,
      ]),
      EditorView.updateListener.of((u) => {
        if (u.docChanged) changed();
        if (u.docChanged || u.selectionSet) status();
      }),
    ];
  }

  /** Read the file (again), keeping the cursor where it was. `draft`: unsaved text to put back. */
  async function load(draft = null) {
    const t = await ctx.readText();
    const keep = view ? view.state.selection.main.head : 0;
    file = { path: t.path, name: t.name, modified: t.modified, size: t.size, readonly: t.readonly };
    ctx.setTitle(t.name);
    const text = draft != null ? draft : t.text;
    const state = EditorState.create({ doc: text, extensions: extensions(t.text, t.name, t.readonly) });
    saved = EditorState.create({ doc: t.text, extensions: [EditorState.lineSeparator.of(t.text.includes("\r\n") ? "\r\n" : "\n")] }).doc;
    if (view) view.setState(state); else view = new EditorView({ state, parent: root });
    const at = Math.min(keep, view.state.doc.length);
    view.dispatch({ selection: { anchor: at }, scrollIntoView: true });
    changedOnDisk = conflict = false;
    changed();
    status();
  }

  async function save(force) {
    if (!view || saving || (file && file.readonly)) return;
    if (!force && !unsaved() && !changedOnDisk) return;
    saving = true;
    actions();
    say(tr("Saving…"), 0);
    const text = view.state.doc.toString();
    try {
      const r = await ctx.saveText(text, { force });
      file.modified = r.modified;
      file.size = r.size;
      saved = view.state.doc;
      changedOnDisk = conflict = false;
      say(tr("Saved"));
    } catch (e) {
      const why = String((e && e.message) || e);
      if (/changed on disk/.test(why)) { conflict = true; say(tr("It changed on disk since it was opened. Save anyway, or Reload?"), 0); }
      else say(tr("Couldn't save: {why}", { why }), 0);
    } finally {
      saving = false;
      changed();
    }
  }

  // Changed on disk (another program, or Paw Agent)? Nothing unsaved: read it again.
  async function check() {
    if (!file || !shown || saving || conflict) return;
    let s;
    try { s = await ctx.statText(); } catch { return; }
    if (s.modified === file.modified && s.size === file.size) return;
    if (!unsaved()) {
      try { await load(); say(tr("Reloaded: it changed on disk")); } catch {}
    } else if (!changedOnDisk) {
      changedOnDisk = true;
      say(tr("It changed on disk. Reload, or save to overwrite it."), 0);
      actions();
    }
  }
  const poll = setInterval(check, POLL_MS);

  ctx.on("action", ({ id }) => {
    if (id === "save") save(false);
    else if (id === "force") save(true);
    else if (id === "reload") load().then(() => { note = ""; status(); }).catch((e) => say(tr("Couldn't open it: {why}", { why: e.message }), 0));
    if (view) view.focus();
  });
  ctx.on("visible", (on) => { shown = on; if (on) check(); });
  ctx.on("close", () => clearInterval(poll));

  // What Paw Agent beside the tab may ask (plugin.json's tools).
  ctx.tool("shown", ({ max_chars } = {}) => {
    if (!view || !file) return { file: null, note: "No file is open in this tab." };
    const doc = view.state.doc, sel = view.state.selection.main, max = Math.max(1000, Math.min(60000, Number(max_chars) || 60000));
    const pos = (p) => { const l = doc.lineAt(p); return { line: l.number, column: p - l.from + 1 }; };
    const text = doc.toString();
    return {
      file: file.path,
      language: language ? language.name : "Plain text",
      unsaved: unsaved(),
      ...(file.readonly ? { readonly: true } : {}),
      lines: doc.lines,
      cursor: pos(sel.head),
      selection: sel.empty ? null : { from: pos(sel.from), to: pos(sel.to), text: doc.sliceString(sel.from, Math.min(sel.to, sel.from + 20000)) },
      text: text.length > max ? text.slice(0, max) : text,
      ...(text.length > max ? { truncated: true, chars: text.length } : {}),
    };
  });

  if (!ctx.file) { root.textContent = tr("No file is open in this tab."); return; }
  ctx.setStatus(tr("Loading…"));
  // Unsaved text from before (the tab's state) comes back.
  const st = ctx.state || {};
  ctx.readText().then(async (t) => {
    const draft = typeof st.draft === "string" && st.draft !== t.text ? st.draft : null;
    await load(draft);
    if (draft != null) say(st.base != null && st.base !== t.modified ? tr("Unsaved changes from before are back. The file changed on disk since.") : tr("Unsaved changes from before are back."), 0);
    view.focus();
  }).catch((e) => {
    root.textContent = tr("Couldn't open it: {why}", { why: (e && e.message) || e });
    ctx.setStatus("");
  });
});
