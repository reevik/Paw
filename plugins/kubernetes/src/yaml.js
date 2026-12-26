// The YAML editor in the Kubernetes tab: CodeMirror 6, with YAML's colors,
// folding, search and what's wrong marked as you type. kubernetes.js uses it
// through window.yamlEditor; colors and fonts are the page's CSS variables.
import { EditorState, Compartment } from "@codemirror/state";
import {
  EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, dropCursor,
  rectangularSelection, crosshairCursor, highlightSpecialChars, placeholder,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { searchKeymap, highlightSelectionMatches, search } from "@codemirror/search";
import { syntaxHighlighting, HighlightStyle, indentOnInput, bracketMatching, foldGutter, foldKeymap, indentUnit, syntaxTree } from "@codemirror/language";
import { linter, lintGutter, lintKeymap } from "@codemirror/lint";
import { tags as t } from "@lezer/highlight";
import { yaml } from "@codemirror/lang-yaml";
import { problems, indentAfter } from "./problems.js";

const mix = (color, n) => `color-mix(in srgb, var(--${color}) ${n}%, transparent)`;
const wave = (color) => ({ backgroundImage: "none", textDecoration: `underline wavy var(--${color}) 1px`, textUnderlineOffset: "3px" });
const look = [
  EditorView.theme({
    "&": { color: "var(--fg)", backgroundColor: "transparent", height: "100%", fontSize: "12px" },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": { fontFamily: "var(--mono)", lineHeight: "1.5" },
    ".cm-content": { caretColor: "var(--accent)", padding: "6px 0" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)", borderLeftWidth: "2px" },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": { backgroundColor: mix("accent", 28) },
    ".cm-gutters": { backgroundColor: "transparent", color: "var(--dim)", border: "none" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--fg)" },
    ".cm-activeLine": { backgroundColor: mix("fg", 4) },
    ".cm-selectionMatch": { backgroundColor: mix("fg", 10) },
    "&.cm-focused .cm-matchingBracket, &.cm-focused .cm-nonmatchingBracket": { backgroundColor: "transparent", outline: "1px solid var(--dim)" },
    ".cm-searchMatch": { backgroundColor: mix("yellow", 28), outline: "none" },
    ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: mix("yellow", 58) },
    ".cm-placeholder": { color: "var(--dim)", whiteSpace: "pre" },
    ".cm-foldPlaceholder": { backgroundColor: "transparent", border: "1px solid var(--dim)", color: "var(--dim)" },
    ".cm-panels": { backgroundColor: "var(--bg)", color: "var(--fg)" },
    ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--border)", borderRadius: "8px 8px 0 0" },
    ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--border)" },
    ".cm-panel.cm-search": { padding: "6px 26px 6px 8px" },
    ".cm-panels input, .cm-panels button, .cm-panels label": { font: "12px -apple-system, BlinkMacSystemFont, system-ui, sans-serif", color: "var(--fg)" },
    ".cm-textfield": { backgroundColor: "var(--soft)", border: "1px solid var(--border)", borderRadius: "5px", padding: "2px 6px" },
    ".cm-button": { backgroundImage: "none", backgroundColor: "var(--soft)", border: "1px solid var(--border)", borderRadius: "5px" },
    ".cm-tooltip": { color: "var(--fg)", backgroundColor: "var(--bg)", border: "1px solid var(--border)", borderRadius: "6px", overflow: "hidden" },
    ".cm-diagnostic": { font: "12px/1.4 -apple-system, BlinkMacSystemFont, system-ui, sans-serif", padding: "5px 9px" },
    ".cm-diagnostic-error": { borderLeft: "3px solid var(--red)" },
    ".cm-lintRange-error": wave("red"),
    ".cm-lintRange-active": { backgroundColor: mix("red", 14) },
    ".cm-gutter-lint": { width: "12px" },
    ".cm-gutter-lint .cm-gutterElement": { padding: "0 0 0 3px" },
    ".cm-lint-marker": { width: "7px", height: "7px", marginTop: "6px" },
    ".cm-lint-marker-error": { content: "''", backgroundColor: "var(--red)", borderRadius: "2px" },
    ".cm-lintPoint-error:after": { borderBottomColor: "var(--red)" },
  }),
  syntaxHighlighting(HighlightStyle.define([
    { tag: [t.propertyName, t.definition(t.propertyName)], color: "var(--accent)" },
    { tag: [t.string, t.special(t.string)], color: "var(--green)" },
    { tag: [t.number, t.integer, t.float, t.bool, t.null, t.atom], color: "var(--yellow)" },
    { tag: t.comment, color: "var(--dim)", fontStyle: "italic" },
    { tag: [t.meta, t.separator, t.punctuation, t.squareBracket, t.brace], color: "var(--dim)" },
    { tag: [t.typeName, t.labelName, t.keyword], color: "var(--yellow)" },
  ])),
];

/** Return at a line's end: the next line where YAML wants it. */
function newLine({ state, dispatch }) {
  const r = state.selection.main, line = state.doc.lineAt(r.head);
  if (state.readOnly || state.selection.ranges.length > 1 || !r.empty || line.text.slice(r.head - line.from).trim()) return false;
  for (let n = syntaxTree(state).resolveInner(r.head, -1); n; n = n.parent)
    if (/^(BlockLiteralContent|QuotedLiteral|FlowMapping|FlowSequence)$/.test(n.name)) return false;
  const n = indentAfter(state.sliceDoc(line.from, r.head));
  if (n == null) return false;
  dispatch(state.update({ changes: { from: r.head, to: line.to, insert: state.lineBreak + " ".repeat(n) }, selection: { anchor: r.head + 1 + n }, scrollIntoView: true, userEvent: "input" }));
  return true;
}

const plain = (s) => s.replace(/\r\n?/g, "\n");

/** An editor in `parent`. words: CodeMirror's own, translated; what: a
 *  problem's words by its kind; onChange(text): the user typed; onSave: ⌘S. */
function yamlEditor(parent, { words = {}, what = {}, onChange, onSave }) {
  const lock = new Compartment(), hint = new Compartment();
  let key = null, readOnly = false, empty = "", quiet = false;
  const locked = () => [EditorState.readOnly.of(readOnly), EditorView.contentAttributes.of(readOnly ? { "aria-readonly": "true" } : {})];
  const start = (doc) => EditorState.create({ doc, extensions: [
    lintGutter(), lineNumbers(), foldGutter(), highlightActiveLineGutter(), highlightSpecialChars(), history(), drawSelection(), dropCursor(),
    EditorState.allowMultipleSelections.of(true), indentOnInput(), bracketMatching(), rectangularSelection(), crosshairCursor(),
    highlightActiveLine(), highlightSelectionMatches(), search({ top: true }),
    EditorState.phrases.of(words), indentUnit.of("  "), EditorState.tabSize.of(2),
    EditorView.contentAttributes.of({ "aria-label": "YAML", spellcheck: "false", autocorrect: "off", autocapitalize: "off" }),
    yaml(), look, lock.of(locked()), hint.of(placeholder(empty)),
    linter((v) => (readOnly ? [] : problems(v.state.doc.toString()).map(({ from, to, what: w }) => ({ from, to, severity: "error", message: what[w] ?? w }))), { delay: 500 }),
    keymap.of([
      { key: "Mod-s", preventDefault: true, run: () => { onSave(); return true; } },
      { key: "Enter", run: newLine },
      ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...foldKeymap, ...lintKeymap, indentWithTab,
    ]),
    EditorView.updateListener.of((u) => { if (u.docChanged && !quiet) onChange(u.state.doc.toString()); }),
  ] });
  const view = new EditorView({ state: start(""), parent });
  // A click on a problem's bubble leaves the keyboard in the text.
  parent.addEventListener("mousedown", (e) => { if (e.target.closest(".cm-tooltip")) e.preventDefault(); });
  return {
    /** Show `text`, unless it's there already. Another `k` (or a text that isn't
     *  what was typed) starts anew: undo never brings back another one's. */
    show(k, text, o = {}) {
      const s = plain(text), same = k === key;
      if (readOnly !== !!o.readOnly || empty !== (o.placeholder ?? "")) {
        readOnly = !!o.readOnly;
        empty = o.placeholder ?? "";
        view.dispatch({ effects: [lock.reconfigure(locked()), hint.reconfigure(placeholder(empty))] });
      }
      if (same && view.state.doc.length === s.length && view.state.doc.toString() === s) return;
      const at = same ? view.state.selection.main.head : 0, top = same ? view.scrollDOM.scrollTop : 0;
      key = k;
      quiet = true;
      view.setState(start(s));
      view.dispatch({ selection: { anchor: Math.min(at, view.state.doc.length) } });
      quiet = false;
      view.scrollDOM.scrollTop = top;
    },
    focus: () => view.focus(),
    /** It was hidden: measure again. */
    shown: () => view.requestMeasure(),
  };
}
window.yamlEditor = yamlEditor;
