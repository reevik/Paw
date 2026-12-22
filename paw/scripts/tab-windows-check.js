#!/usr/bin/env node
// Checks tabs in windows of their own (ui/tabwindows.js): which tabs can
// leave the main window, moving one out and back, what the main window keeps
// of the other windows (and saves to workspace.json), opening them again after
// a restart, and where a torn-off tab lands. It runs the page's own code on a
// stand-in for the rest of Paw, in the main window and in a tab window.
//
//   node paw/scripts/tab-windows-check.js
"use strict";
const fs = require("fs");
const path = require("path");
const vm = require("vm");
const ui = path.join(__dirname, "..", "ui");
const src = fs.readFileSync(path.join(ui, "tabwindows.js"), "utf8");
const app = fs.readFileSync(path.join(ui, "app.js"), "utf8");

let failed = 0;
const ok = (cond, what) => { console.log(`${cond ? "✓" : "✗"} ${what}`); if (!cond) failed++; };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** A window running tabwindows.js: `win` is null for the main window. */
function makeWindow(win, { tabs = [], openWindows = [], failOpen = false, mainBounds = null } = {}) {
  const invoked = [], listeners = new Map(), shown = [];
  const sessions = new Map();
  let nextSid = 1;
  const env = {
    location: { search: win ? `?win=${win}` : "" },
    URLSearchParams, console, JSON, String, Math, Number, Set, Map, Promise, setTimeout, clearTimeout,
    window: { screenX: 100, screenY: 50 }, innerWidth: 1200, innerHeight: 800,
    sessions, openTabs: [], procToSid: new Map(), shellToSid: new Map(), waitingPrompts: [], wsReady: true,
    invoked, shown,
    tauriInvoke: async (cmd, a) => {
      invoked.push([cmd, a]);
      if (cmd === "tab_window_open") { if (failOpen) throw new Error("no window"); return "tab-9"; }
      if (cmd === "tab_windows_list") return openWindows;
      if (cmd === "main_window_bounds") return mainBounds;
      if (cmd === "tab_window_tabs") return tabs;
      return null;
    },
    listen: (ev, fn) => listeners.set(ev, fn),
    // As app.js does: the tab as saved, the tab back from it.
    tabSnapshot: (S, o) => ({ id: S.pawId, title: S.title, group: S.group, move: !!o?.move }),
    restoreTab: async (t) => {
      const S = { sid: nextSid++, pawId: t.id, title: t.title, moved: t.moved, replay: [] };
      sessions.set(S.sid, S); env.openTabs.push(S.sid); return S;
    },
    replayEvents: () => {}, select: (sid) => shown.push(sid), saveWorkspaceSoon: () => {}, trayUpdateSoon: () => {},
    sureIn: () => null, answerSure: () => {}, closeBoardView: () => {}, dropWaiting: () => {}, pumpAgents: () => {}, disposeTerm: () => {},
    paneOf: () => null, dropEmptyGroups: () => {}, afterTabGone: () => {}, sys: (S, text) => (S.notes ??= []).push(text),
    tabLabel: (S) => S.title ?? S.pawId, curS: () => sessions.get(env.openTabs[0]),
    hasPendingApproval: () => false, taskNeedsYou: () => 0, agentBusy: (S) => !!S.busy, taskDotState: () => "idle",
    tx: (s, v = {}) => s.replace(/\{(\w+)\}/g, (_, k) => v[k]),
    document: { querySelector: (q) => (q === ".tabbar" ? { getBoundingClientRect: () => ({ top: 0, bottom: 44 }) } : null), body: { classList: { add() {}, remove() {} }, appendChild() {} } },
    getComputedStyle: (n) => ({ backgroundColor: n.bg ?? "", color: "rgb(1, 2, 3)", font: "13px sans-serif" }),
    requestAnimationFrame: (fn) => { fn(); return 0; }, cancelAnimationFrame: () => {},
    $: () => ({}),
  };
  vm.createContext(env);
  vm.runInContext(src + "\n;this.api = { WIN, DETACHED, MY_WINDOW, tabWindows, canDetach, releaseTab, adoptTabs, detachTab, plugBack, leaveTabWindow, tabWindowSnapshots, reopenTabWindows, listenToTabWindows, focusTabWindowOf, bootTabWindow, outOfTabBar, dropTorn, beginTear, otherWindowsTray, MAIN_WINDOW_ACTIONS, get leaving() { return leavingWindow; } };", env);
  const add = (S) => { S.sid = nextSid++; sessions.set(S.sid, S); env.openTabs.push(S.sid); return S; };
  return { env, api: env.api, invoked, listeners, add, fire: (ev, payload) => listeners.get(ev)({ payload }) };
}
const calls = (w, cmd) => w.invoked.filter(([c]) => c === cmd).map(([, a]) => a);
const tick = () => new Promise((r) => setTimeout(r, 0));

(async () => {
  // ---------- which window this is ----------
  {
    const m = makeWindow(null), t = makeWindow("tab-3"), bad = makeWindow("prefs");
    ok(!m.api.DETACHED && m.api.MY_WINDOW === "main", "the main window listens for its own events (and everyone's)");
    ok(t.api.DETACHED && t.api.MY_WINDOW === "tab-3", "a tab window listens for its own (its label from ?win=)");
    ok(!bad.api.DETACHED && bad.api.MY_WINDOW === "main", "a ?win= that isn't a tab window's label is ignored");
  }

  // ---------- what can leave ----------
  {
    const w = makeWindow(null);
    const plain = w.add({ pawId: "a1" });
    ok(w.api.canDetach(plain), "an agent or terminal tab can move to a window of its own");
    ok(!w.api.canDetach(w.add({ pawId: "t", task: {} })), "a plan stays (the main window runs it)");
    ok(!w.api.canDetach(w.add({ pawId: "s", stepOf: { task: "t" } })), "so do a plan's steps");
    ok(!w.api.canDetach(w.add({ pawId: "f", factory: { id: 1 } })) && !w.api.canDetach(w.add({ pawId: "n", nodeOf: {} })), "and factories and their nodes");
    ok(!w.api.canDetach(w.add({ pawId: "r", raw: true })), "and a full-screen program in a terminal");
    ok(!w.api.canDetach(w.add({ pawId: "u", plugin: { unsaved: true } })) && w.api.canDetach(w.add({ pawId: "v", plugin: { key: "x" } })), "and a plugin tab with unsaved changes (one without can go)");
    const q = w.add({ pawId: "q" });
    w.env.waitingPrompts.push({ S: q });
    ok(!w.api.canDetach(q), "and a tab with a prompt waiting for a free agent");
    ok(!w.api.canDetach(null), "no tab: nothing to move");
    ok(w.api.MAIN_WINDOW_ACTIONS.has("new-tab") && w.api.MAIN_WINDOW_ACTIONS.has("split-row") && !w.api.MAIN_WINDOW_ACTIONS.has("close-tab"),
      "new tabs and splits are the main window's; closing a tab isn't");
  }

  // ---------- moving a tab out ----------
  {
    const w = makeWindow(null);
    const S = w.add({ pawId: "a1", title: "Build", group: "g1", proc: 7, shell: 9 });
    w.env.procToSid.set(7, S.sid); w.env.shellToSid.set(9, S.sid);
    await w.api.detachTab(S, { x: 10, y: 20, w: 800, h: 600 });
    const [open] = calls(w, "tab_window_open");
    ok(open && open.tabs.length === 1 && open.tabs[0].id === "a1" && open.tabs[0].move, "the tab goes to a new window, all of it");
    ok(open && open.tabs[0].group === undefined, "without its group (groups are the main window's)");
    ok(open && same(open.bounds, { x: 10, y: 20, w: 800, h: 600 }) && open.title === "Build", "where it was dropped, named after the tab");
    ok(!w.env.sessions.size && !w.env.openTabs.length, "it's gone from the main window");
    ok(!w.env.procToSid.has(7) && !w.env.shellToSid.has(9), "its agent and shell aren't the main window's any more");
    ok(!calls(w, "paw_agent_close").length && !calls(w, "shell_close").length && !calls(w, "remove_agent").length, "and nothing it runs was stopped");
    const d = makeWindow(null);
    const T = d.add({ pawId: "b1" });
    await d.api.detachTab(T);
    const [o2] = calls(d, "tab_window_open");
    ok(o2 && o2.bounds.x === 148 && o2.bounds.y === 98, "from its menu: the window opens beside this one");
    const f = makeWindow(null, { failOpen: true });
    f.add({ pawId: "c1", title: "Stays" });
    await f.api.detachTab([...f.env.sessions.values()][0]);
    const back = [...f.env.sessions.values()];
    ok(back.length === 1 && back[0].pawId === "c1" && back[0].notes?.[0]?.includes("no window"), "no window could open: the tab stays, and says why");
  }

  // ---------- what the main window keeps of the others ----------
  {
    const w = makeWindow(null);
    w.api.listenToTabWindows();
    w.fire("tab:state", { win: "tab-1", tabs: [{ id: "a1" }, { id: "a2" }], tray: [{ id: "a1", state: "working" }], bounds: { x: 1, y: 2, w: 900, h: 600 } });
    ok(same(w.api.tabWindowSnapshots(), [{ id: "a1", window: { win: "tab-1", bounds: { x: 1, y: 2, w: 900, h: 600 } } }, { id: "a2", window: { win: "tab-1", bounds: { x: 1, y: 2, w: 900, h: 600 } } }]),
      "workspace.json gets the other windows' tabs, each marked with its window");
    ok(same(w.api.otherWindowsTray(), [{ id: "a1", state: "working" }]), "the menu bar lists them too");
    w.fire("tab:state", { win: "tab-1", tabs: [{ id: "a1" }, { id: "a2" }] });
    ok(w.api.tabWindows.get("tab-1").bounds.x === 1 && w.api.otherWindowsTray().length === 1, "a report without a place or menu entries keeps the last ones");
    w.api.focusTabWindowOf("a2");
    ok(same(calls(w, "tab_window_focus").pop(), { win: "tab-1" }), "picking one in the menu bar brings its window forward");
    ok(!w.api.focusTabWindowOf("zz"), "a tab that's nowhere: nothing");
    await w.fire("tab:dock", { win: "tab-1", tabs: [{ id: "a2" }], closed: false });
    await tick();
    ok([...w.env.sessions.values()].some((S) => S.pawId === "a2" && S.moved), "a tab plugged back is a tab of the main window again (attached, not restarted)");
    ok(same(w.api.tabWindows.get("tab-1").tabs, [{ id: "a1" }]), "and no longer counted as the other window's");
    w.fire("tab:state", { win: "tab-1", tabs: [{ id: "a1" }, { id: "a2" }] });
    ok(same(w.api.tabWindows.get("tab-1").tabs, [{ id: "a1" }]), "a late report from that window doesn't bring it back (it'd open twice after a restart)");
    await w.fire("tab:dock", { win: "tab-1", tabs: [{ id: "a1" }], closed: true });
    await tick();
    ok(!w.api.tabWindows.has("tab-1") && w.env.sessions.size === 2, "its last tab back: the window is forgotten");
    w.fire("tab:state", { win: "tab-2", tabs: [{ id: "x" }] });
    w.fire("tab:gone", { win: "tab-2" });
    ok(!w.api.tabWindows.has("tab-2"), "a window whose last tab was closed is forgotten too");
    await w.api.adoptTabs([{ id: "a1" }]);
    ok(w.env.sessions.size === 2, "a tab that's here already isn't adopted twice");
  }

  // ---------- after a restart ----------
  {
    const w = makeWindow(null);
    const n = await w.api.reopenTabWindows([
      { id: "a1", title: "One", window: { win: "tab-4", bounds: { x: 5, y: 6, w: 700, h: 500 } } },
      { id: "a2", window: { win: "tab-4", bounds: { x: 5, y: 6, w: 700, h: 500 } } },
      { id: "b1", summary: "Other", window: { win: "tab-7", bounds: null } },
    ]);
    const opens = calls(w, "tab_window_open");
    ok(n === 2 && opens.length === 2, "each window the tabs had opens again");
    ok(same(opens[0].tabs, [{ id: "a1", title: "One" }, { id: "a2" }]) && same(opens[0].bounds, { x: 5, y: 6, w: 700, h: 500 }) && opens[0].title === "One",
      "with its tabs, where it was");
    ok(opens[1].title === "Other" && opens[1].bounds === null, "a window with no place saved opens in the middle");
    const again = makeWindow(null, { openWindows: [{ win: "tab-4", tabs: [{ id: "a1" }], bounds: null }] });
    const m = await again.api.reopenTabWindows([{ id: "a1", window: { win: "tab-4" } }]);
    ok(m === 1 && !calls(again, "tab_window_open").length && same(again.api.tabWindows.get("tab-4").tabs, [{ id: "a1" }]),
      "a main window that only loaded again keeps the windows still open (none twice)");
    const none = makeWindow(null, { failOpen: true });
    await none.api.reopenTabWindows([{ id: "c1", window: { win: "tab-1" } }]);
    ok([...none.env.sessions.values()].some((S) => S.pawId === "c1"), "no window can open: its tabs come to the main window");
  }

  // ---------- in a tab window ----------
  {
    const t = makeWindow("tab-2", { tabs: [{ id: "a1", title: "One" }] });
    await t.api.bootTabWindow();
    ok(t.env.openTabs.length === 1 && [...t.env.sessions.values()][0].moved, "a tab window shows the tabs it was given, attached to what they run");
    ok(t.listeners.has("tab:plug-back"), "its close button plugs them back");
    const S = [...t.env.sessions.values()][0];
    await t.api.plugBack();
    const [dock] = calls(t, "tab_window_dock");
    ok(dock && dock.close && dock.tabs.length === 1 && dock.tabs[0].id === "a1" && dock.tabs[0].move, "plugging back hands the tab to the main window and closes this one");
    ok(t.api.leaving, "after which it tells the main window nothing more");
    ok(!calls(t, "paw_agent_close").length && !calls(t, "shell_close").length, "and nothing it runs was stopped");
    void S;
  }
  {
    const t = makeWindow("tab-2", { tabs: [{ id: "a1" }, { id: "a2" }] });
    await t.api.bootTabWindow();
    const second = [...t.env.sessions.values()].find((S) => S.pawId === "a2");
    await t.api.plugBack(second);
    const [dock] = calls(t, "tab_window_dock");
    ok(dock && !dock.close && dock.tabs.length === 1 && dock.tabs[0].id === "a2" && !t.api.leaving, "one tab of several back: the window stays with the rest");
  }
  {
    const empty = makeWindow("tab-5", { tabs: [] });
    await empty.api.bootTabWindow();
    ok(calls(empty, "tab_window_gone").length === 1, "a tab window with nothing to show goes away");
  }

  // ---------- dragging a tab off the bar ----------
  {
    const w = makeWindow(null);
    const out = w.api.outOfTabBar;
    ok(!out({ clientX: 300, clientY: 30 }) && !out({ clientX: 300, clientY: 70 }), "along the tab bar (or just below it) the tab only moves among the others");
    ok(out({ clientX: 300, clientY: 90 }), "well below the bar it tears off");
    ok(out({ clientX: -20, clientY: 20 }) && out({ clientX: 1230, clientY: 20 }) && out({ clientX: 300, clientY: -20 }), "and out of the window on any side");
    const S = w.add({ pawId: "a1" });
    await w.api.dropTorn(S, { screenX: 500, screenY: 300 }, { gx: 40, gy: 12 });
    const [open] = calls(w, "tab_window_open");
    ok(open && open.bounds.x === 500 - 40 - 84 && open.bounds.y === 300 - 12 - 8 && open.bounds.w === 840 && open.bounds.h === 640, "let go: its window opens with the tab under the pointer");
  }
  {
    const main = { x: 0, y: 0, w: 1000, h: 800 };
    const t = makeWindow("tab-2", { tabs: [{ id: "a1" }], mainBounds: main });
    await t.api.bootTabWindow();
    const S = [...t.env.sessions.values()][0];
    await t.api.dropTorn(S, { screenX: 1500, screenY: 300 }, { gx: 0, gy: 0 });
    ok(!calls(t, "tab_window_open").length && !calls(t, "tab_window_dock").length, "a tab window's only tab dropped beside it: nothing (the window moves by its bar)");
    await t.api.dropTorn(S, { screenX: 400, screenY: 300 }, { gx: 0, gy: 0 });
    ok(calls(t, "tab_window_dock").length === 1, "dropped on the main window: it plugs back in");
    const hidden = makeWindow("tab-3", { tabs: [{ id: "a1" }, { id: "a2" }], mainBounds: null });
    await hidden.api.bootTabWindow();
    await hidden.api.dropTorn([...hidden.env.sessions.values()][1], { screenX: 400, screenY: 300 }, { gx: 0, gy: 0 });
    ok(calls(hidden, "tab_window_open").length === 1 && !calls(hidden, "tab_window_dock").length, "with the main window hidden, one of several tabs gets a window of its own");
  }

  // ---------- the dragged tab follows the pointer past the window's edge ----------
  {
    const w = makeWindow(null);
    const fake = () => {
      const node = { style: {}, classList: { add() {}, remove() {} }, remove() { node.removed = true; } };
      return node;
    };
    const clone = Object.assign(fake(), { bg: "rgb(40, 40, 44)" });
    const el = Object.assign(fake(), {
      getBoundingClientRect: () => ({ left: 100, top: 8, width: 200, height: 30 }),
      cloneNode: () => clone,
      querySelector: (q) => (q === ".label" ? { textContent: "Build" } : q === ".dot" ? { bg: "rgb(0, 200, 0)" } : null),
    });
    // Taken 30px into the tab, then slid along the bar (it changed places) before being pulled down.
    const t = w.api.beginTear(el, { gx: 30, gy: 12 }, { clientX: 130, clientY: 20, screenX: 530, screenY: 120 }, null);
    await tick();
    const [show] = calls(w, "tab_ghost_show");
    ok(show && show.look.label === "Build" && show.look.bg === "rgb(40, 40, 44)" && show.look.dot === "rgb(0, 200, 0)", "it's drawn in a window of its own, looking like the tab");
    ok(show && show.x === 500 && show.y === 108 && show.w === 200 && show.h === 30, "where the tab was, as big");
    ok(clone.style.visibility === "hidden", "once that window is up, the copy in the page hides (it can't leave the window)");
    t.at({ clientX: 1400, clientY: 300, screenX: 1800, screenY: 400 });
    await tick();
    ok(same(calls(w, "tab_ghost_move").pop(), { x: 1770, y: 388 }), "and follows the pointer, out of the window too");
    t.cancel();
    await tick();
    ok(calls(w, "tab_ghost_hide").length === 1 && clone.removed, "let go: it goes");
    const slid = makeWindow(null);
    // The tab slid two places left in the bar: it's at 100 now, the pointer at 520 (taken 30px in).
    const t3 = slid.api.beginTear(el, { gx: 30, gy: 12 }, { clientX: 130, clientY: 70, screenX: 920, screenY: 170 }, null);
    t3.at({ clientX: 130, clientY: 90, screenX: 920, screenY: 190 });
    await tick();
    const [show3] = calls(slid, "tab_ghost_show");
    ok(show3 && show3.x === 890 && show3.y === 158 && same(calls(slid, "tab_ghost_move").pop(), { x: 890, y: 178 }),
      "after sliding along the bar first, the pointer stays where it took the tab");
    t3.cancel();
    const early = makeWindow(null);
    const t2 = early.api.beginTear(el, { gx: 30, gy: 12 }, { clientX: 130, clientY: 20, screenX: 530, screenY: 120 }, null);
    t2.cancel();
    await tick();
    ok(calls(early, "tab_ghost_hide").length === 1, "let go before its window is up: it goes when it comes");
  }

  // ---------- app.js: a moved tab keeps its waiting approvals ----------
  {
    const start = app.indexOf("/** A line as saved;");
    const end = app.indexOf("function workspaceSnapshot()");
    const env = { LINE_KEEP: 20000, trimEvent: () => null, isPasted: () => false, String };
    vm.createContext(env);
    vm.runInContext(app.slice(start, end) + "\n;this.persistableLine = persistableLine;", env);
    const card = { stream: "approval", id: 4, kind: "paw", state: "pending", proc: 11, request: 3, items: [] };
    const saved = env.persistableLine(card), moved = env.persistableLine(card, true);
    ok(saved.state === "expired" && saved.proc === undefined, "saved for a restart, a Paw Agent question expires (its turn is gone)");
    ok(moved.state === "pending" && moved.proc === 11 && moved.request === 3, "moved to another window, it can still be answered there");
    ok(/\.map\(\(l\) => persistableLine\(l, move\)\)/.test(app), "tabSnapshot passes `move` (not map's index) to persistableLine");
  }

  // ---------- the window's listeners ----------
  ok(/tauriListen\(event, [^\n]*\{ target: MY_WINDOW \}\)/.test(app), "app.js listens for this window's events only (and everyone's), not another window's menu");
  ok(app.indexOf('<script src="tabwindows.js">') === -1 && fs.readFileSync(path.join(ui, "index.html"), "utf8").indexOf('src="tabwindows.js"') < fs.readFileSync(path.join(ui, "index.html"), "utf8").indexOf('src="app.js"'),
    "tabwindows.js loads before app.js");

  console.log(failed ? `\n${failed} failed` : "\nall passed");
  process.exitCode = failed ? 1 : 0;
})();
