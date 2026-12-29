// Tabs in windows of their own (src-tauri/src/tab_windows.rs).
//
// Drag a tab down out of the tab bar (or past the window's edge) and let go:
// it opens in a window of its own and goes on there as before. Its agent and
// shell keep running (they're in the daemon) and the new window re-attaches
// to them. "Move to New Window" in the tab's menu does the same.
//
// Plugging it back in: the window's plug button, its close button, "Move to
// Paw's Window" in the tab's menu, or dragging the tab onto the main window.
//
// The main window keeps what these windows show (tab:state), so
// workspace.json has their tabs too and they open in windows of their own
// again after a restart.
//
// Loaded before app.js: what's here runs once app.js has loaded.

/** This page's window: null in the main window, else a tab window's label ("tab-N"). */
const WIN = (() => {
  const w = new URLSearchParams(location.search).get("win");
  return w && /^tab-\d+$/.test(w) ? w : null;
})();
/** In a tab's own window. */
const DETACHED = WIN != null;
/** Events for this window only (and those for every window). */
const MY_WINDOW = WIN ?? "main";

/** The main window's record of the other windows: win -> { tabs, tray, bounds }. */
const tabWindows = new Map();
/** This tab window is going away: nothing more to report to the main window. */
let leavingWindow = false;

/** What only the main window does; a tab window hands it over (and the main window comes to the front). */
const MAIN_WINDOW_ACTIONS = new Set(["new-tab", "new-tab-with", "new-plan", "new-factory", "split-row", "split-column", "toggle-sidebar", "toggle-panel", "toggle-events", "check-updates"]);

/** Plans and their steps, and factories, stay in the main window (it runs them);
 *  so does a full-screen program in a terminal (its screen can't come along),
 *  and a plugin tab with unsaved changes (they're only in this window). */
function canDetach(S) {
  return !!S && !S.task && !S.stepOf && !S.factory && !S.nodeOf && !S.raw && !S.plugin?.unsaved && !waitingPrompts.some((w) => w.S === S);
}

/** Take tab S out of this window without stopping anything; returns it as saved, to go elsewhere. */
function releaseTab(S) {
  const t = tabSnapshot(S, { move: true });
  delete t.group; // groups belong to a window
  if (sureIn(S)) answerSure(sureIn(S), false);
  closeBoardView(S);
  dropWaiting(S);
  if (S.working) { S.working = false; setTimeout(pumpAgents, 0); }
  disposeTerm(S);
  if (S.proc != null) procToSid.delete(S.proc);
  if (S.shell != null) shellToSid.delete(S.shell);
  const P = paneOf(S);
  sessions.delete(S.sid);
  const idx = openTabs.indexOf(S.sid);
  openTabs.splice(idx, 1);
  dropEmptyGroups();
  afterTabGone(P, idx);
  saveWorkspaceSoon();
  return t;
}

/** Tabs from another window (as saved), here now: attached to their running
 *  agent and shell, what they missed replayed. The last one is shown. */
async function adoptTabs(tabs) {
  let last = null;
  for (const t of tabs ?? []) {
    if (!t || [...sessions.values()].some((x) => x.pawId === t.id)) continue;
    const S = await restoreTab({ ...t, moved: true });
    if (!S) continue;
    const missed = S.replay ?? [];
    delete S.replay;
    replayEvents(missed);
    last = S;
  }
  if (last) select(last.sid);
  saveWorkspaceSoon();
  return last;
}

/** Where a tab window opens when nothing says (beside this one). */
function newWindowBounds() {
  return { x: window.screenX + 48, y: window.screenY + 48, w: Math.max(600, Math.round(innerWidth * 0.7)), h: Math.max(420, Math.round(innerHeight * 0.8)) };
}

/** Move tab S into a window of its own. */
async function detachTab(S, bounds = null) {
  if (!canDetach(S)) return;
  const title = tabLabel(S);
  const tab = releaseTab(S);
  try {
    await tauriInvoke("tab_window_open", { tabs: [tab], title, bounds: bounds ?? newWindowBounds() });
  } catch (e) {
    // No window: the tab stays here.
    const back = await adoptTabs([tab]);
    if (back) sys(back, tx("Couldn't open a window for this tab: {error}", { error: String(e?.message ?? e) }));
    return;
  }
  if (DETACHED && !openTabs.length) leaveTabWindow();
}

/** From a tab window: tab S (or every tab here) back into the main window. */
async function plugBack(S = null) {
  if (!DETACHED) return;
  const list = S ? [S] : openTabs.map((sid) => sessions.get(sid)).filter(Boolean);
  if (!list.length) return leaveTabWindow();
  const close = list.length >= openTabs.length;
  if (close) leavingWindow = true;
  const tabs = list.map(releaseTab);
  try {
    await tauriInvoke("tab_window_dock", { tabs, close });
  } catch (e) {
    leavingWindow = false;
    const back = await adoptTabs(tabs);
    if (back) sys(back, tx("Couldn't move this tab back: {error}", { error: String(e?.message ?? e) }));
    return;
  }
  if (!close) reportTabWindow(true);
}

/** This tab window's last tab is gone (closed, or moved on): the window goes too. */
function leaveTabWindow() {
  if (!DETACHED) return;
  leavingWindow = true;
  tauriInvoke("tab_window_gone").catch(() => {});
}

/** A tab's entry in the menu bar's list. */
function trayEntry(S) {
  return {
    id: S.pawId,
    label: tabLabel(S),
    state: hasPendingApproval(S) || (S.task && taskNeedsYou(S)) ? "needs"
      : agentBusy(S) || (S.task && taskDotState(S) === "running") ? "working"
      : waitingPrompts.some((w) => w.S === S) ? "waiting" : "idle",
  };
}

/** The menu bar's entries for tabs in windows of their own (main window). */
const otherWindowsTray = () => [...tabWindows.values()].flatMap((w) => w.tray ?? []);

/** Tell the main window what this tab window shows now (debounced; `now` at once). */
let reportTimer = null;
function reportTabWindow(now = false) {
  if (!DETACHED || leavingWindow || !wsReady) return;
  clearTimeout(reportTimer);
  const send = () => {
    if (leavingWindow) return;
    const list = openTabs.map((sid) => sessions.get(sid)).filter(Boolean);
    if (!list.length) return;
    tauriInvoke("tab_window_state", {
      tabs: list.map((S) => tabSnapshot(S)),
      tray: list.map(trayEntry),
      title: tabLabel(curS() ?? list[0]),
    }).catch(() => {});
  };
  if (now) send();
  else reportTimer = setTimeout(send, 400);
}

/** The main window's part saved to workspace.json: each tab window's tabs, marked with it. */
function tabWindowSnapshots() {
  return [...tabWindows].flatMap(([win, w]) => (w.tabs ?? []).map((t) => ({ ...t, window: { win, bounds: w.bounds ?? null } })));
}

/** After a restart: open the windows tabs had of their own (main window). A
 *  main window that only loaded again keeps the ones still open. */
async function reopenTabWindows(saved) {
  const open = await tauriInvoke("tab_windows_list").catch(() => []);
  if (open.length) {
    for (const w of open) tabWindows.set(w.win, { tabs: w.tabs ?? [], tray: [], bounds: w.bounds ?? null });
    return open.length;
  }
  const byWin = new Map();
  for (const t of saved) {
    const k = String(t.window?.win ?? "");
    if (!byWin.has(k)) byWin.set(k, { bounds: t.window?.bounds ?? null, tabs: [] });
    const { window: _w, ...tab } = t;
    byWin.get(k).tabs.push(tab);
  }
  let n = 0;
  for (const w of byWin.values()) {
    const first = w.tabs[0];
    const title = first.title || first.autoTitle || first.summary || "Paw";
    // Its window opens and tells the main window about itself (tab:state).
    if (await tauriInvoke("tab_window_open", { tabs: w.tabs, title, bounds: w.bounds }).then(() => true, () => false)) n++;
    else await adoptTabs(w.tabs); // no window: the tabs come here
  }
  return n;
}

/** The main window: what the tab windows tell it. */
function listenToTabWindows() {
  listen("tab:state", ({ payload: p }) => {
    if (!p?.win) return;
    // Tabs it has handed back already aren't its any more.
    const here = new Set([...sessions.values()].map((S) => S.pawId));
    const was = tabWindows.get(p.win);
    const tabs = (p.tabs ?? []).filter((t) => !here.has(t.id));
    tabWindows.set(p.win, {
      tabs,
      tray: (p.tray ?? was?.tray ?? []).filter((x) => !here.has(x.id)),
      bounds: p.bounds ?? was?.bounds ?? null,
    });
    trayUpdateSoon();
    saveWorkspaceSoon();
  });
  listen("tab:gone", ({ payload: p }) => {
    tabWindows.delete(p?.win);
    trayUpdateSoon();
    saveWorkspaceSoon();
  });
  listen("tab:dock", async ({ payload: p }) => {
    const ids = new Set((p?.tabs ?? []).map((t) => t.id));
    const w = tabWindows.get(p?.win);
    if (p?.closed) tabWindows.delete(p.win);
    else if (w) { w.tabs = w.tabs.filter((t) => !ids.has(t.id)); w.tray = (w.tray ?? []).filter((x) => !ids.has(x.id)); }
    await adoptTabs(p?.tabs ?? []);
    trayUpdateSoon();
  });
}

/** The menu bar picked a tab that's in a window of its own: that window, in front. */
function focusTabWindowOf(id) {
  for (const [win, w] of tabWindows) {
    if ((w.tabs ?? []).some((t) => t.id === id) || (w.tray ?? []).some((x) => x.id === id)) {
      tauriInvoke("tab_window_focus", { win }).catch(() => {});
      return true;
    }
  }
  return false;
}

/** A tab window starting: its tabs, attached to what they run. */
async function bootTabWindow() {
  document.body.classList.add("detached");
  document.querySelector(".app")?.classList.add("sidebar-hidden", "no-anim");
  $("tab-plug").onclick = () => plugBack();
  const tabs = await tauriInvoke("tab_window_tabs").catch(() => []);
  await adoptTabs(tabs);
  wsReady = true;
  if (!openTabs.length) return leaveTabWindow();
  // Its close button: the tabs go back to the main window.
  listen("tab:plug-back", () => plugBack());
  // Where it is goes into workspace.json (it opens there again after a restart).
  listen("tauri://move", () => reportTabWindow());
  listen("tauri://resize", () => reportTabWindow());
  reportTabWindow(true);
}

// ---------- dragging a tab out ----------

/** The pointer is far enough from the tab bar (or out of the window) to tear the tab off. */
function outOfTabBar(ev) {
  const bar = document.querySelector(".tabbar")?.getBoundingClientRect();
  if (!bar) return false;
  return ev.clientY > bar.bottom + 36 || ev.clientY < -8 || ev.clientX < -8 || ev.clientX > innerWidth + 8 || ev.clientY > innerHeight + 8;
}

/** The tab, lifted off the bar: a copy follows the pointer. It's drawn in a
 *  little window of its own (tab_windows.rs › tab_ghost_show), so it can go
 *  past this window's edge; until that window is up, or without one, a copy
 *  in the page does. `grab`: where on the tab the pointer took it (when
 *  pressed: the tab may have changed places since); `ev`: the pointer now;
 *  `d`: the reordering under way, if any. */
function beginTear(el, grab, ev, d) {
  if (d) { for (const u of d.units[d.idx]) u.style.transform = ""; d.shift = 0; }
  const box = el.getBoundingClientRect();
  const ghost = el.cloneNode(true);
  ghost.classList.remove("dragging", "active");
  ghost.classList.add("tab-ghost");
  ghost.style.width = `${box.width}px`;
  document.body.appendChild(ghost);
  el.classList.add("torn");
  document.body.classList.add("tab-tearing");
  const { gx, gy } = grab;
  let native = false, gone = false, last = null, frame = 0;
  const css = (node, prop) => (node ? getComputedStyle(node)[prop] : "");
  const label = el.querySelector(".label");
  const look = {
    label: label?.textContent ?? "",
    bg: css(ghost, "backgroundColor"),
    fg: css(ghost, "color"),
    dot: css(el.querySelector(".dot"), "backgroundColor"),
    font: css(label, "font"),
  };
  const sx = ev.screenX - gx, sy = ev.screenY - gy;
  tauriInvoke("tab_ghost_show", { look, x: sx, y: sy, w: box.width, h: box.height }).then(() => {
    if (gone) return tauriInvoke("tab_ghost_hide").catch(() => {});
    native = true;
    ghost.style.visibility = "hidden";
    if (last) move(last);
  }, () => {});
  // One move per frame: the window follows the pointer, it doesn't queue up behind it.
  const move = (ev) => {
    last = { screenX: ev.screenX, screenY: ev.screenY };
    if (!native || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      tauriInvoke("tab_ghost_move", { x: last.screenX - gx, y: last.screenY - gy }).catch(() => {});
    });
  };
  return {
    gx, gy,
    at(ev) {
      ghost.style.transform = `translate(${ev.clientX - gx}px, ${ev.clientY - gy}px)`;
      move(ev);
    },
    cancel() {
      gone = true;
      if (frame) cancelAnimationFrame(frame);
      if (native) tauriInvoke("tab_ghost_hide").catch(() => {});
      ghost.remove();
      el.classList.remove("torn");
      document.body.classList.remove("tab-tearing");
    },
  };
}

/** Let go of a torn-off tab at the pointer: over the main window (from a tab
 *  window) it plugs back in; anywhere else it gets a window of its own there. */
async function dropTorn(S, ev, tear) {
  const x = ev.screenX, y = ev.screenY;
  if (DETACHED) {
    const m = await tauriInvoke("main_window_bounds").catch(() => null);
    if (m && x >= m.x && x <= m.x + m.w && y >= m.y && y <= m.y + m.h) return plugBack(S);
    // Alone here already: its window moves by its tab bar.
    if (openTabs.length < 2) return;
  }
  const w = Math.max(600, Math.round(innerWidth * 0.7)), h = Math.max(420, Math.round(innerHeight * 0.8));
  // The tab lands under the pointer (past the traffic lights).
  detachTab(S, { x: x - tear.gx - 84, y: y - tear.gy - 8, w, h });
}
