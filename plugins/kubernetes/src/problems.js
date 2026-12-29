// What's wrong with a YAML text, as far as its syntax tells: [{ from, to, what }].
// The parser finds most of it; it lets tabs, open quotes, "a: b: c" and a key
// given twice pass, which kubectl doesn't.
import { yamlLanguage } from "@codemirror/lang-yaml";

const MAX = 20;

/** How far to indent a new line after `line` (its text up to the cursor); null:
 *  as the editor does. Under "key:" and "key: |" one step in; after "- a: 1"
 *  below the a. */
export function indentAfter(line) {
  const [, space, dashes, rest] = line.match(/^( *)((?:- +)*)(.*)$/), s = rest.replace(/\s+#.*$/, "").trimEnd();
  if (/^#/.test(s)) return null;
  if (/^[^"'{[].*:$|^(["']).*\1:$|: +[|>][+-]?\d?$/.test(s)) return space.length + dashes.length + 2;
  return dashes && /^[^"'{[][^:]*: |^(["']).*\1: /.test(s) ? space.length + dashes.length : null;
}

export function problems(text) {
  const found = [], lines = new Set();
  const lineAt = (p) => text.lastIndexOf("\n", p - 1) + 1;
  const add = (from, to, what) => {
    // Nothing there (the text's end, an empty line): the end of what's before.
    if (from >= to && !text.slice(lineAt(from)).split("\n", 1)[0].trim()) {
      to = text.slice(0, from).trimEnd().length;
      from = Math.max(lineAt(to), to - 1);
    } else if (from >= to) to = from + Math.max(1, text.slice(from).split("\n", 1)[0].trimEnd().length);
    // One per line says enough.
    const line = lineAt(from);
    if (lines.has(line) || found.length >= MAX) return;
    lines.add(line);
    found.push({ from, to: Math.min(Math.max(to, from), text.length), what });
  };
  const blocks = []; // block text (|, >) may hold anything
  const later = [];
  yamlLanguage.parser.parse(text).iterate({
    enter(n) {
      if (n.type.isError) { later.push([n.from, n.to]); return; }
      if (n.name === "BlockLiteral") blocks.push([n.from, n.to]);
      else if (n.name === "QuotedLiteral") {
        const s = text.slice(n.from, n.to), q = s[0];
        const inside = q === "'" ? s.slice(1).replace(/''/g, "") : s.slice(1).replace(/\\[^]/g, "");
        if (!inside.endsWith(q)) add(n.from, n.from + s.split("\n", 1)[0].length, "quote");
      } else if (n.name === "BlockMapping" || n.name === "FlowMapping") {
        const keys = new Set();
        for (const p of n.node.getChildren("Pair")) {
          const k = p.getChild("Key");
          if (!k) continue;
          const name = text.slice(k.from, k.to).trim().replace(/^(["'])(.*)\1$/, "$2");
          if (keys.has(name) && name !== "<<") add(k.from, k.to, "twice");
          keys.add(name);
          const v = p.getChild("BlockMapping")?.getChild("Pair");
          if (n.name === "BlockMapping" && v && v.from < (text.indexOf("\n", k.to) + 1 || text.length)) add(v.from, v.to, "colon");
        }
      }
    },
  });
  for (const m of text.matchAll(/^ *\t[ \t]*(?=[^\s])/gm))
    if (!blocks.some(([a, b]) => m.index >= a && m.index < b)) add(m.index, m.index + m[0].length, "tab");
  for (const [a, b] of later) add(a, b, "syntax");
  return found.sort((a, b) => a.from - b.from);
}
