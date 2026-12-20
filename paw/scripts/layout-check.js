#!/usr/bin/env node
// Checks Paw's panes: closing panes leaves the others filling the window, with
// no empty strip where a closed pane was. It runs app.js's own layout code
// (renderLayout, buildNode, removePane…) on a stand-in for the page.
//
//   node paw/scripts/layout-check.js             # ui/app.js
//   node paw/scripts/layout-check.js other.js    # another copy of it
"use strict";
const fs = require("fs");
const path = require("path");

const file = process.argv[2] ?? path.join(__dirname, "..", "ui", "app.js");
const src = fs.readFileSync(file, "utf8");

/** A top-level function's source, by name. */
function grab(name) {
  const m = new RegExp(`^(async )?function ${name}\\(`, "m").exec(src);
  if (!m) throw new Error(`app.js has no function ${name}`);
  const open = src.indexOf("{", src.indexOf(")", m.index));
  for (let j = open, d = 0; j < src.length; j++) {
    if (src[j] === "{") d++;
    else if (src[j] === "}" && --d === 0) return src.slice(m.index, j + 1);
  }
  throw new Error(`function ${name} doesn't end`);
}
const arrow = (name) => new RegExp(`^const ${name} = .*$`, "m").exec(src)?.[0] ?? "";
const names = ["renderLayout", "buildNode", "makeDivider", "findLeaf", "removePane", "findParentOf"];
if (/^function shareOf\(/m.test(src)) names.push("shareOf");
const code = names.map(grab).join("\n") + "\n" + arrow("firstPaneIn");

// Just enough of the page for them.
const el = (cls = "") => ({
  className: cls, style: {}, children: [], parent: null,
  appendChild(c) { c.parent = this; this.children.push(c); },
  remove() { if (this.parent) this.parent.children = this.parent.children.filter((x) => x !== this); this.parent = null; },
  set innerHTML(_) { for (const c of this.children) c.parent = null; this.children = []; },
  classList: { toggle() {}, add() {}, remove() {}, contains() { return false; } },
  addEventListener() {},
});
const host = el("panes");
const env = {
  $: (id) => (id === "panes" ? host : el()),
  document: { createElement: () => el(), addEventListener() {}, removeEventListener() {}, body: el() },
  sessions: new Map(), withPane() {}, requestAnimationFrame() {}, fitTerm() {}, focusPane() {}, renderHeader() {}, showTermView() {},
};
const api = new Function(...Object.keys(env), `var layout, panes;\n${code}\nreturn { renderLayout, removePane, set(l, p) { layout = l; panes = p; } };`)(...Object.values(env));

let fails = 0;
const check = (ok, what) => { console.log((ok ? "ok   " : "FAIL ") + what); if (!ok) fails++; };
const grow = (x) => (x.style.flex ? parseFloat(x.style.flex) : 1);
const kidsOf = (x) => x.children.filter((c) => !/divider/.test(c.className));
/** Every split's children grow to fill it: their grow factors add up to 1. */
const fills = (x) => !/split/.test(x.className) || (Math.abs(kidsOf(x).reduce((a, c) => a + grow(c), 0) - 1) < 1e-9 && kidsOf(x).every(fills));

/** Three panes side by side with these sizes; close some, look at what's left. */
function scenario(what, sizes, close) {
  const ps = ["A", "B", "C"].map((id) => ({ id, root: el("pane"), sid: id }));
  const panes = new Map(ps.map((p) => [p.id, p]));
  api.set({ type: "split", dir: "row", children: ps.map((pane) => ({ type: "pane", pane })), sizes: [...sizes] }, panes);
  api.renderLayout();
  for (const id of close) api.removePane(panes.get(id));
  const top = host.children[0];
  if (panes.size === 1) check(top === [...panes.values()][0].root && grow(top) === 1, `${what}: the last pane fills the window (flex ${JSON.stringify(top.style.flex ?? "")})`);
  else check(fills(top), `${what}: the panes left fill the window (${kidsOf(top).map((c) => c.style.flex).join(" | ")})`);
}

// The shell, a File Browser and an Image tab; a divider dragged on the way.
scenario("close both side panes", [0.8, 0.7, 0.5], ["B", "C"]);
scenario("close the right pane, then the middle one", [0.8, 0.7, 0.5], ["C", "B"]);
scenario("close the left pane after a drag", [1.3, 0.2, 0.5], ["A"]);
scenario("close one of three", [1, 0.5, 0.5], ["A"]);

console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);
