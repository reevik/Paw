#!/usr/bin/env node
// Checks what Paw Agent knows of Paw's window and does in it (ui/plugins.js):
// which plugin tabs answer its tools, what it's told about them, where its
// calls go (the tab argument), and Paw's window tools paw__window, paw__open
// and paw__close; and the File Browser's go (plugins/file-browser). It runs
// the window's own code on a stand-in for the rest of Paw.
//
//   node paw/scripts/window-tools-check.js
"use strict";
const fs = require("fs");
const path = require("path");
const src = fs.readFileSync(path.join(__dirname, "..", "ui", "plugins.js"), "utf8");
(async () => {
const code = src.slice(src.indexOf("// ---------- plugin tools: Paw Agent and what's open"), src.indexOf("/** A plugin tab in its pane"));
const posted = [], invoked = [], did = [];
const worker = { postMessage: (m) => posted.push(m) };
const fbTools = [{ name: "shown", description: "What it shows", input: { type: "object", properties: { limit: { type: "integer" } } } }, { name: "select", description: "Select", changes: true }, { name: "go", description: "Go", changes: true }];
const fbEntry = { manifest: { id: "file-browser", name: "File Browser" }, worker, tools: fbTools, skill: "Use shown first." };
const edEntry = { manifest: { id: "editor", name: "Editor" }, worker, tools: [{ name: "shown", description: "The file", input: null }], skill: "" };
const clockEntry = { manifest: { id: "clock", name: "Clock" }, worker, tools: [], skill: "" };
const offEntry = { manifest: { id: "notes", name: "Notes" }, worker: null, tools: [{ name: "get", description: "x" }], skill: "" };
const tabViews = new Map([["file-browser/files", { id: "file-browser", label: "File Browser", folders: true }], ["file-browser/image", { id: "file-browser", label: "Image", files: ["image/*"] }], ["editor/editor", { id: "editor", label: "Editor", files: ["text/*"] }], ["clock/c", { id: "clock", label: "Clock" }]]);
const agent = { sid: 1, pawId: "a1", proc: 11, agent: { name: "Paw Agent" }, cwd: "/work" };
const other = { sid: 5, pawId: "a2", proc: 12, agent: { name: "Paw Agent" }, cwd: "/elsewhere", busy: true };
const fb = { sid: 2, pawId: "p1", plugin: { key: "file-browser/files", follows: "a1" }, view: { pid: "file-browser", vid: 21 } };
const fb2 = { sid: 3, pawId: "p2", plugin: { key: "file-browser/files", follows: "a2" }, view: { pid: "file-browser", vid: 22 } };
const img = { sid: 4, pawId: "p4", plugin: { key: "file-browser/image", state: { source: "/work/cat.png" }, usedAt: 50 }, view: { pid: "file-browser", vid: 24 } };
const ed = { sid: 7, pawId: "p5", plugin: { key: "editor/editor", file: "/work/notes.md", unsaved: true }, view: { pid: "editor", vid: 25 } };
const clock = { sid: 8, pawId: "p6", plugin: { key: "clock/c" }, view: { pid: "clock", vid: 26 } };
const fresh = { sid: 9, pawId: "p7", plugin: { key: "file-browser/files", follows: "a2" }, view: null };
const sessions = new Map([agent, fb, fb2, img, ed, clock, other, fresh].map((S) => [S.sid, S]));
const openTabs = [1, 2, 3, 4, 7, 8, 5, 9];
const rect = (left, top, right, bottom) => ({ left, top, right, bottom, width: right - left, height: bottom - top });
const mkPane = (id, sid, r) => ({ id, sid, root: { getBoundingClientRect: () => r } });
const P1 = mkPane(1, 1, rect(0, 0, 500, 800)), P2 = mkPane(2, 2, rect(500, 0, 1000, 400)), P3 = mkPane(3, 4, rect(500, 400, 1000, 800));
const panes = new Map([[1, P1], [2, P2], [3, P3]]);
const layout = { type: "split", dir: "row", children: [{ type: "pane", pane: P1 }, { type: "split", dir: "column", children: [{ type: "pane", pane: P2 }, { type: "pane", pane: P3 }] }] };
const pluginHost = { plugins: new Map([["file-browser", fbEntry], ["editor", edEntry], ["clock", clockEntry], ["notes", offEntry]]), tabViews, toolCalls: new Map(),
  open: new Map([[21, { tools: ["shown", "select", "go"] }], [22, { tools: ["shown", "select", "go"] }], [24, { tools: ["shown", "select"] }], [25, { tools: ["shown"] }]]), seq: 1 };
const env = {
  sessions, pluginHost, openTabs, layout, panes, focusedPane: P1,
  paneOf: (S) => [...panes.values()].find((p) => p.sid === S?.sid) ?? null,
  procToSid: new Map([[11, 1], [12, 5]]),
  invoke: async (cmd, a) => {
    invoked.push([cmd, a]);
    if (cmd === "open_probe") {
      const s = a.source.startsWith("/") ? a.source : `${a.cwd}/${a.source}`;
      if (/^https?:/.test(a.source)) return { kind: "url", path: a.source };
      if (s.endsWith(".png")) return { kind: "image", path: s, mime: "image/png" };
      if (s.endsWith(".md")) return { kind: "text", path: s };
      if (s.endsWith("/sub")) return { kind: "folder", path: s };
      return { kind: "other", path: s };
    }
  },
  portOf: (entry, vid) => entry?.worker, console, Date, setTimeout, clearTimeout, String, JSON,
  $: (id) => (id === "panes" ? { getBoundingClientRect: () => rect(0, 0, 1000, 800) } : null),
  pluginTabView: (S) => tabViews.get(S?.plugin?.key), tabLabel: (S) => `T-${S.pawId}`, isBusy: (S) => !!S.busy,
  followedTab: (T) => [...sessions.values()].find((S) => S.pawId === T.plugin.follows && !S.plugin) ?? null,
  focusPane: (P) => did.push(["focus", P.id]), splitPane: async (dir, open) => { did.push(["split", dir]); await open(); }, select: (sid) => did.push(["select", sid]),
  closeSession: async (sid) => { did.push(["close", sid]); sessions.delete(sid); },
  openFolderView: async (S) => did.push(["folder-view", S.pawId]),
  pluginTabForFolder: () => ({ key: "file-browser/files" }), pluginTabForFile: (m) => (m.startsWith("image/") ? { key: "file-browser/image" } : m.startsWith("text/") ? { key: "editor/editor" } : null),
  showInPlugin: async (S, v, what) => did.push(["show", v.key, what.source]),
  openTextFile: async (S, p) => { did.push(["text", p]); return true; },
};
const f = new Function(...Object.keys(env), code + "; return { pluginTabsIn, pluginToolsFor, sendPluginTools, pluginToolCall, windowToolCall, paneWhere };")(...Object.values(env));
let ok = 0, bad = 0; const check = (w, c, i) => { c ? ok++ : bad++; console.log(c ? "ok  " : "FAIL", w, c ? "" : JSON.stringify(i)); };
const tick = () => new Promise((r) => setTimeout(r, 5));
const last = () => invoked.at(-1)[1];

// Which tabs answer
const fbs = f.pluginTabsIn(agent).get("file-browser").map((T) => T.pawId);
check("every File Browser and Image tab in the window, on screen or following first", fbs[0] === "p1" || fbs[0] === "p4" ? fbs.length === 4 : false, fbs);
check("a plugin without tools: none", !f.pluginTabsIn(agent).has("clock"));
check("a plugin tab itself has no agent: nothing", f.pluginTabsIn(fb).size === 0 && f.pluginToolsFor(fb).tools.length === 0);

// What Paw Agent gets
const t = f.pluginToolsFor(agent);
const names = t.tools.map((x) => x.name);
check("Paw's window tools first, then every running plugin's", JSON.stringify(names) === JSON.stringify(["paw__window", "paw__open", "paw__close", "file-browser__shown", "file-browser__select", "file-browser__go", "editor__shown"]), names);
check("…a plugin that's off: none of its tools", !names.some((n) => n.startsWith("notes__")));
check("…plugin tools get a tab argument, their own inputs kept", t.tools[3].input.properties.tab && t.tools[3].input.properties.limit && t.tools[6].input.properties.tab && t.tools[6].input.type === "object");
check("…window tools: window only reads, open and close change", JSON.stringify(t.tools.slice(0, 3).map((x) => x.changes)) === "[false,true,true]");
check("…Paw's skill and the plugin's", t.skills.map((s) => s.plugin).join() === "Paw,File Browser" && /paw__window/.test(t.skills[0].text));
await f.sendPluginTools(agent);
check("before a prompt: sent to Paw Agent", invoked.at(-1)[0] === "paw_agent_plugins" && last().id === 11 && last().tools.length === 7);
invoked.length = 0;
await f.sendPluginTools(other);
check("an agent tab with no plugin tab near it: gets them too", invoked.length === 1 && last().id === 12);

// Plugin tool calls
f.pluginToolCall({ id: 11, request: 1, tool: "file-browser__go", args: { folder: ".." }, ts: Date.now() });
let m = posted.at(-1);
check("no tab given: a tab that answers the tool (the File Browser, not the Image tab used last)", m.vid === 21 && m.name === "go" && m.args.folder === "..", m);
f.pluginToolCall({ id: 11, request: 2, tool: "file-browser__shown", args: { tab: "p2" }, ts: Date.now() });
m = posted.at(-1);
check("tab given: that one, even off screen and following another tab; tab isn't passed on", m.vid === 22 && !("tab" in m.args), m);
f.pluginToolCall({ id: 11, request: 3, tool: "file-browser__shown", args: { tab: "p5" }, ts: Date.now() }); await tick();
check("a tab of another plugin: refused", last().request === 3 && !last().ok && /no tab p5/.test(last().text), last());
posted.length = 0;
f.pluginToolCall({ id: 11, request: 4, tool: "file-browser__shown", args: { tab: "p7" }, ts: Date.now() }); await tick();
check("a tab not on screen since Paw started: says paw__open shows it", posted.length === 0 && /paw__open/.test(last().text), last());
f.pluginToolCall({ id: 11, request: 5, tool: "file-browser__rm", args: {}, ts: Date.now() }); await tick();
check("a tool the plugin doesn't declare: refused, never sent", posted.length === 0 && last().request === 5 && !last().ok);
f.pluginToolCall({ id: 11, request: 6, tool: "notes__get", args: {}, ts: Date.now() }); await tick();
check("a plugin that's off: refused", posted.length === 0 && last().request === 6 && !last().ok);
f.pluginToolCall({ id: 99, request: 7, tool: "paw__window", args: {}, ts: Date.now() }); await tick();
check("not a tab of this window: no answer", last().request !== 7);
for (const k of pluginHost.toolCalls.values()) clearTimeout(k.timer);

// paw__window
let request = 100;
const call = async (name, args = {}) => {
  const req = ++request;
  f.pluginToolCall({ id: 11, request: req, tool: `paw__${name}`, args, ts: Date.now() });
  // Its answer (paw__open waits a little for a new tab to start).
  let a;
  for (let i = 0; i < 100 && !a; i++) { await tick(); a = invoked.find(([c, x]) => c === "paw_agent_plugin_result" && x.request === req)?.[1]; }
  if (!a) return { error: "no answer" };
  return a.ok ? JSON.parse(a.text) : { error: a.text };
};
const w = await call("window");
check("panes in reading order, with where each is", JSON.stringify(w.panes) === JSON.stringify([{ pane: 1, where: "left", tab: "a1" }, { pane: 2, where: "top right", tab: "p1" }, { pane: 3, where: "bottom right", tab: "p4" }]), w.panes);
const byId = Object.fromEntries(w.tabs.map((x) => [x.id, x]));
check("every tab, in the tab bar's order", w.tabs.map((x) => x.id).join() === "a1,p1,p2,p4,p5,p6,a2,p7");
check("its own tab: you, its pane, the keys", byId.a1.you && byId.a1.pane === 1 && byId.a1.focused && byId.a1.kind === "agent" && byId.a1.folder === "/work");
check("another agent: working, off screen, no conversation", byId.a2.kind === "agent" && byId.a2.working === true && !("pane" in byId.a2) && !byId.a2.you);
check("a File Browser: its folder, the tab it follows, its tools", byId.p1.plugin === "File Browser" && byId.p1.shows.folder === "/work" && byId.p1.follows === "a1" && byId.p1.tools.join() === "file-browser__shown,file-browser__select,file-browser__go", byId.p1);
check("an Image tab: the image, only the tools it answers", byId.p4.view === "Image" && byId.p4.shows.image === "/work/cat.png" && byId.p4.tools.join() === "file-browser__shown,file-browser__select", byId.p4);
check("the Editor: its file, unsaved", byId.p5.shows.file === "/work/notes.md" && byId.p5.unsaved === true);
check("a tab not shown yet: says how to make it answer", /paw__open/.test(byId.p7.note));

// paw__open
did.length = 0;
let r = await call("open", { path: "cat.png" });
check("an image: shown in the Image tab, from the agent's folder", did.some((d) => d[0] === "show" && d[1] === "file-browser/image" && d[2] === "/work/cat.png") && r.id === "p4", { did, r });
did.length = 0;
r = await call("open", { path: "notes.md" });
check("a text file: in the Editor", did.some((d) => d[0] === "text" && d[1] === "/work/notes.md") && r.id === "p5", { did, r });
r = await call("open", { path: "https://example.com/x.png" });
check("a web address: refused", /not web addresses/.test(r.error), r);
r = await call("open", { path: "/work/sub" });
check("a folder: refused, pointing at the File Browser", /is a folder/.test(r.error), r);
r = await call("open", { path: "/work/app.command" });
check("anything else (never opened in another app): refused", /only images and text files/.test(r.error) && !invoked.some(([c]) => c === "open_path"), r);
did.length = 0;
r = await call("open", { tab: "p2" });
check("a tab off screen: into a pane beside the agent's", did.some((d) => d[0] === "split") && did.some((d) => d[0] === "select" && d[1] === 3), did);
r = await call("open", { tab: "a1" });
check("its own tab: refused", /your own tab/.test(r.error));
r = await call("open", { path: "a.png", tab: "p2" });
check("two things at once: refused", /one of/.test(r.error));
did.length = 0;
r = await call("open", { file_browser: true });
check("its File Browser", did.some((d) => d[0] === "folder-view" && d[1] === "a1"));

// paw__close
r = await call("close", { tab: "p5" });
check("the Editor with unsaved changes: refused", /unsaved/.test(r.error) && sessions.has(7));
r = await call("close", { tab: "a2" });
check("an agent tab: refused", /agent tab/.test(r.error) && sessions.has(5));
r = await call("close", { tab: "a1" });
check("its own tab: refused", /your own tab/.test(r.error) && sessions.has(1));
r = await call("close", { tab: "p4" });
check("the Image tab: closed", r.closed === "p4" && !sessions.has(4));
r = await call("close", { tab: "zz" });
check("a tab that isn't there: refused", /no tab zz/.test(r.error));

// Where panes are
const box = rect(0, 0, 900, 600);
check("three columns: left, middle, right", [rect(0, 0, 300, 600), rect(300, 0, 600, 600), rect(600, 0, 900, 600)].map((x) => f.paneWhere(x, box)).join() === "left,middle,right");
check("one pane: the whole window", f.paneWhere(box, box) === "whole window");
check("stacked: top, bottom", f.paneWhere(rect(0, 0, 900, 300), box) === "top" && f.paneWhere(rect(0, 300, 900, 600), box) === "bottom");

// The File Browser's go: where it goes (a cd in the tab it follows).
const fbSrc = fs.readFileSync(path.join(__dirname, "..", "..", "plugins", "file-browser", "main.js"), "utf8");
const at = fbSrc.indexOf("  async goFor(");
let end = fbSrc.indexOf(") {", at) + 2, depth = 0; // its body, after the parameters
for (; end < fbSrc.length; end++) { if (fbSrc[end] === "{") depth++; else if (fbSrc[end] === "}" && --depth === 0) break; }
const Go = new Function(`return class { ${fbSrc.slice(at, end + 1)} }`)();
const go = async (here, folder) => {
  const cds = [];
  const g = Object.assign(new Go(), { here, ctx: { cd: async (p) => cds.push(p) } });
  try { const r = await g.goFor({ folder }); return { r, cds }; } catch (e) { return { error: e.message, cds }; }
};
let g = await go("/work/app", "..");
check("go ..: the folder above, as a cd", g.cds.join() === "/work" && g.r.folder === "/work" && g.r.from === "/work/app", g);
g = await go("/work", "images/./raw/");
check("go to a folder's name: inside the one shown", g.cds.join() === "/work/images/raw", g);
g = await go("/work/app", "/tmp/../var/log");
check("go to a full path, .. resolved", g.cds.join() === "/var/log", g);
g = await go("/", "..");
check("go .. at the top: stays at /", g.r.folder === "/" && g.cds.length === 0, g);
g = await go("/work", "");
check("go nowhere: refused", /which folder/.test(g.error) && !g.cds.length, g);
g = await go("", "images");
check("a name with no folder shown: refused", /full path/.test(g.error) && !g.cds.length, g);

console.log(bad ? `${bad} failed, ${ok} passed` : `all ${ok} passed`);
process.exit(bad ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
