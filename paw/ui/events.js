// The event console: the topics events go to, and the events themselves with
// what came of each (src-tauri/src/events.rs). A panel under the tabs, for
// finding out whether an event arrived, what was in it, who heard it, and why
// a factory didn't start.
//
// Topics are the ones events came in on, the ones a factory here sends when a
// run of it ends (factory/<id>), and those that something listens to without
// an event so far. The history is the background process's: its newest 500
// events since it started.
//
// Loaded before app.js, which calls initEventConsole once the page is set up.

/* exported initEventConsole, restoreEventConsole, toggleEventConsole, showEvents, eventCame */

const evc = {
  open: false,
  /** The topic (or pattern) picked on the left; null: all of them. */
  topic: null,
  filter: "",
  /** Every event known, oldest first: { id, topic, source, time, data, heard }. */
  events: [],
  /** How many the background process keeps. */
  keep: 500,
  /** Which plugins of this window heard which event: id → [plugin id]. */
  plugins: new Map(),
  /** Cleared: only events after this one show. */
  after: 0,
  /** The events opened up. */
  shown: new Set(),
  loading: null,
  /** What factories did, said while the history was on its way. */
  early: [],
  error: "",
  /** Events that came while you were looking further up. */
  unseen: 0,
};

// ---------- what there is ----------
/** An event on a topic came; plugins: the ones of this window that heard it. */
function eventCame(ev, plugins = []) {
  if (DETACHED) return;
  if (ev.id <= (evc.events.at(-1)?.id ?? 0)) {
    // In the history already (it was on its way), or numbers that start
    // over: another background process.
    const known = evc.events.some((e) => e.id === ev.id && e.time === ev.time);
    if (!known) reloadEvents({ fresh: true });
    if (plugins.length) evc.plugins.set(ev.id, plugins);
    return;
  }
  if (plugins.length) evc.plugins.set(ev.id, plugins);
  evc.events.push({ ...ev, heard: [] });
  while (evc.events.length > evc.keep) {
    const gone = evc.events.shift();
    evc.plugins.delete(gone.id);
    evc.shown.delete(gone.id);
    $("ev-list")?.querySelector(`details[data-ev="${gone.id}"]`)?.remove();
  }
  if (!evc.open || evc.loading) return;
  renderTopics();
  if (!inView(evc.events.at(-1))) return;
  const list = $("ev-list"), follow = atEnd(list);
  if (!list.querySelector("details")) { renderEvents(); return; }
  list.insertAdjacentHTML("beforeend", eventHtml(evc.events.at(-1)));
  if (follow) toEnd(); else { evc.unseen++; renderUnseen(); }
  renderCount();
}

/** What a factory did with an event (paw:event_heard). */
function eventHeard(id, heard) {
  if (evc.loading) evc.early.push([id, heard]);
  const ev = evc.events.find((e) => e.id === id);
  if (!ev || ev.heard.some((h) => h.factory === heard.factory)) return;
  ev.heard.push(heard);
  const el = evc.open ? $("ev-list").querySelector(`details[data-ev="${id}"]`) : null;
  if (!el) return;
  const follow = atEnd($("ev-list"));
  const came = el.querySelector(".ev-came");
  came.innerHTML = cameHtml(ev);
  came.title = cameText(ev);
  const who = el.querySelector(".ev-who");
  if (who) who.innerHTML = whoHtml(ev);
  if (follow) toEnd();
}

/** The history again. fresh: what's here is another background process's. */
function reloadEvents({ fresh = false } = {}) {
  if (fresh) { evc.events = []; evc.plugins.clear(); evc.shown.clear(); evc.after = 0; evc.unseen = 0; }
  if (!evc.open) return null;
  evc.early = [];
  return (evc.loading ??= invoke("events_history")
    .then((r) => {
      evc.error = "";
      evc.keep = r.keep || evc.keep;
      const got = r.events ?? [], last = got.at(-1)?.id ?? 0;
      // Those that came meanwhile stay.
      evc.events = [...got, ...evc.events.filter((e) => e.id > last)].slice(-evc.keep);
    })
    .catch((e) => {
      // A background process that was going before Paw was updated.
      evc.error = /events_history/.test(String(e))
        ? tx("Paw's background process is from before the event console. Quit Paw from the menu bar and open it again.")
        : tx("Couldn't get the events: {error}", { error: e });
    })
    .finally(() => {
      evc.loading = null;
      const early = evc.early;
      evc.early = [];
      for (const [id, h] of early) eventHeard(id, h);
      renderEventConsole();
    }));
}

const eventText = (e) => (e.text ??= `${e.topic} ${e.source} ${JSON.stringify(e.data)}`.toLowerCase());
const inView = (e) => e.id > evc.after && (!evc.topic || topicMatches(evc.topic, e.topic)) && (!evc.filter || eventText(e).includes(evc.filter));
const factoryLabel = (id) => factoryById(id)?.factory?.name || id;
const pluginLabel = (id) => pluginHost.plugins.get(id)?.manifest?.name || id;

/** Who listens, to what: { kind, id, pattern, paused, match }. Only what runs here. */
function topicListeners() {
  const out = [];
  for (const [id, st] of Object.entries(factoryState.triggers.factories ?? {})) {
    if (st?.topic && !isElsewhere(id)) out.push({ kind: "factory", id, pattern: st.topic, paused: !!st.paused, match: factoryById(id)?.factory?.trigger?.match ?? "" });
  }
  for (const [id, pats] of pluginHost.topicSubs) for (const pattern of pats) out.push({ kind: "plugin", id, pattern });
  return out;
}

/** The topics: { topic, events }, those with events first. */
function topicList(listeners = topicListeners()) {
  const n = new Map();
  for (const e of evc.events) if (e.id > evc.after) n.set(e.topic, (n.get(e.topic) ?? 0) + 1);
  const quiet = new Set();
  for (const l of listeners) if (l.pattern !== "*") quiet.add(l.pattern);
  for (const f of factoryState.list) if (f.factory && !isElsewhere(f.id)) quiet.add(`factory/${f.id}`);
  // The one picked stays, whatever happens to it.
  if (evc.topic) quiet.add(evc.topic);
  const by = (a, b) => a.topic.localeCompare(b.topic);
  return {
    busy: [...n].map(([topic, events]) => ({ topic, events })).sort(by),
    quiet: [...quiet].filter((t) => !n.has(t)).map((topic) => ({ topic, events: evc.events.filter((e) => e.id > evc.after && topicMatches(topic, e.topic)).length })).sort(by),
  };
}

// ---------- drawing ----------
function renderEventConsole() {
  if (!evc.open) return;
  renderTopics();
  renderEvents();
}

/** Does a listener's pattern take what this row stands for (a topic, or a pattern)? */
const listensTo = (l, topic) => topicMatches(l.pattern, topic) || l.pattern === topic || (topic.endsWith("/*") && topicMatches(topic, l.pattern));

function renderTopics() {
  const listeners = topicListeners(), { busy, quiet } = topicList(listeners);
  const row = (key, label, n) => {
    const ears = key ? listeners.filter((l) => listensTo(l, key)) : [];
    const who = ears.map((l) => (l.kind === "factory" ? factoryLabel(l.id) : pluginLabel(l.id)));
    return `<button type="button" class="ev-topic${(evc.topic ?? "") === key ? " on" : ""}" data-topic="${esc(key)}" aria-pressed="${(evc.topic ?? "") === key}"${who.length ? ` title="${esc(tx("Heard by {names}", { names: [...new Set(who)].join(", ") }))}"` : ""}>
      <span class="ev-tname">${esc(label)}</span>${ears.length ? `<span class="ev-ear" aria-hidden="true">${EAR}</span>` : ""}${n ? `<span class="ev-n">${n}</span>` : ""}</button>`;
  };
  const total = evc.events.filter((e) => e.id > evc.after).length;
  // Drawn again with every event: the keyboard stays where it was.
  const at = document.activeElement?.closest?.("#ev-topics [data-topic]")?.dataset.topic;
  $("ev-topics").innerHTML = row("", tx("All topics"), total) +
    (busy.length ? `<div class="ev-group">${tx("With events")}</div>${busy.map((t) => row(t.topic, t.topic, t.events)).join("")}` : "") +
    (quiet.length ? `<div class="ev-group">${busy.length ? tx("Other topics") : tx("No events yet")}</div>${quiet.map((t) => row(t.topic, t.topic, t.events)).join("")}` : "");
  if (at !== undefined) [...$("ev-topics").querySelectorAll("[data-topic]")].find((b) => b.dataset.topic === at)?.focus();
  renderEars(listeners);
}
const EAR = `<svg viewBox="0 0 16 16"><path d="M3 9.5a5 5 0 0 1 10 0M5.6 10.5a2.4 2.4 0 0 1 4.8 0"/><circle cx="8" cy="12.5" r=".9" fill="currentColor" stroke="none"/></svg>`;

/** Over the events of one topic: who listens to it. */
function renderEars(listeners = topicListeners()) {
  const box = $("ev-ears");
  box.classList.toggle("hidden", !evc.topic);
  if (!evc.topic) { box.innerHTML = ""; return; }
  const chips = listeners.filter((l) => listensTo(l, evc.topic)).map((l) => {
    const how = [l.pattern !== evc.topic ? l.pattern : "", l.match ? tx("matching {match}", { match: l.match }) : "", l.paused ? tx("paused") : ""].filter(Boolean).join(" · ");
    const text = `${esc(l.kind === "factory" ? factoryLabel(l.id) : pluginLabel(l.id))}${how ? ` <span class="ev-how">${esc(how)}</span>` : ""}`;
    return l.kind === "factory"
      ? `<button type="button" class="ev-chip${l.paused ? " off" : ""}" data-factory="${esc(l.id)}" title="${esc(tx("Open the factory"))}">${text}</button>`
      : `<span class="ev-chip" title="${esc(tx("A plugin"))}">${text}</span>`;
  });
  box.innerHTML = chips.length ? `<span class="ev-lbl">${tx("Listening")}</span>${chips.join("")}` : `<span class="ev-lbl">${tx("Nothing listens to this topic.")}</span>`;
}

function renderEvents() {
  const list = $("ev-list"), view = evc.events.filter(inView);
  evc.unseen = 0;
  renderUnseen();
  renderCount();
  list.classList.toggle("one", !!evc.topic && !evc.topic.includes("*"));
  if (evc.error) { list.innerHTML = `<div class="ev-none"><div>${esc(evc.error)}</div><button type="button" class="tk-btn" data-evact="again">${tx("Try again")}</button></div>`; return; }
  if (view.length) { list.innerHTML = view.map(eventHtml).join(""); toEnd(); return; }
  if (evc.loading && !evc.events.length) { list.innerHTML = ""; return; }
  const cleared = evc.after ? evc.events.filter((e) => e.id <= evc.after).length : 0;
  const port = factoryState.triggers.port || edition.port;
  const topic = evc.topic && !evc.topic.includes("*") && !evc.topic.startsWith("factory/") ? evc.topic : "test";
  const text = evc.filter ? tx("No event here has “{text}” in it.", { text: evc.filter })
    : cleared ? tx("Cleared. New events show up here.")
    : evc.topic ? tx("No events on {topic} yet.", { topic: evc.topic }) : tx("No events yet.");
  list.innerHTML = `<div class="ev-none"><div>${esc(text)}</div>` +
    (cleared ? `<button type="button" class="tk-btn" data-evact="uncleared">${tx(cleared === 1 ? "Show the earlier event" : "Show the {n} earlier events", { n: cleared })}</button>` : "") +
    (!evc.filter ? `<div class="ev-try">${tx("To send one: {command} in a tab, or {curl}", { command: `<code>/event ${esc(topic)} hello</code>`, curl: `<code>curl -d '{"text":"hello"}' http://127.0.0.1:${port}/events/${esc(topic)}</code>` })}</div>` : "") + `</div>`;
}

function renderCount() {
  const all = evc.events.filter((e) => e.id > evc.after).length, n = evc.events.filter(inView).length;
  $("ev-count").textContent = !all ? "" : n !== all ? tx("{n} of {all}", { n, all }) : all >= evc.keep ? tx("the newest {n}", { n: all }) : String(all);
}

function renderUnseen() {
  const b = $("ev-new");
  b.classList.toggle("hidden", !evc.unseen);
  b.textContent = tx(evc.unseen === 1 ? "{n} new event ↓" : "{n} new events ↓", { n: evc.unseen });
}

const evTime = (ms) => { const d = new Date(ms), p = (n, w = 2) => String(n).padStart(w, "0"); return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`; };

function eventHtml(e) {
  const d = JSON.stringify(e.data) ?? "null", open = evc.shown.has(e.id);
  return `<details class="ev" data-ev="${e.id}"${open ? " open" : ""}><summary class="ev-row">
    <span class="ev-time" title="${esc(new Date(e.time).toLocaleString(I18N.locale()))} · #${e.id} · ${esc(tx("From {source}", { source: e.source }))}">${evTime(e.time)}</span>
    <span class="ev-tp" title="${esc(e.topic)}">${esc(e.topic)}</span>
    <span class="ev-src" title="${esc(tx("From {source}", { source: e.source }))}">${esc(e.source)}</span>
    <span class="ev-data">${esc(d.length > 400 ? d.slice(0, 400) + "…" : d)}</span>
    <span class="ev-came" title="${esc(cameText(e))}">${cameHtml(e)}</span>
  </summary>${open ? detailHtml(e) : ""}</details>`;
}

const EV_TONE = { started: "good", queued: "wait", refused: "bad", failed: "bad", paused: "off", no_match: "off", own: "off" };
/** What a factory did, in short. */
const cameWord = (h) => ({
  started: tx("started"), queued: tx("queued"), refused: tx("turned away"), failed: tx("couldn't start"),
  paused: tx("paused"), no_match: tx("no match"), own: tx("its own run"),
})[h.outcome] ?? h.outcome;

/** At the end of an event's line: what the factories did. */
function cameHtml(e) {
  return e.heard.map((h) => `<span class="ev-out ${EV_TONE[h.outcome] ?? "off"}">${esc(factoryLabel(h.factory))} ${esc(cameWord(h))}</span>`).join("");
}

const cameText = (e) => e.heard.map((h) => `${factoryLabel(h.factory)} ${cameWord(h)}`).join(" · ");

/** What a factory did, and why. */
function cameWhy(h) {
  switch (h.outcome) {
    case "started": return tx("It started a run.");
    case "queued": return tx("Its runs are all taken, so this one waits its turn.");
    case "refused": return tx("Too many runs were waiting already (Settings › General › Queued runs), so this event started nothing.");
    case "failed": return tx("The run couldn't start: {error}", { error: h.note.replace(/^couldn't start \((.*)\)$/s, "$1") });
    case "paused": return tx("Its trigger is paused, so this event started nothing.");
    case "no_match": return tx("Its trigger's match doesn't fit this event, so it started nothing.");
    case "own": return tx("This is the end of its own run, which never starts it again.");
    default: return h.note;
  }
}

function whoHtml(e) {
  const lines = e.heard.map((h) => `<div class="ev-did"><span class="ev-dot ${EV_TONE[h.outcome] ?? "off"}"></span><span><button type="button" class="ev-link" data-factory="${esc(h.factory)}"${h.run ? ` data-run="${esc(h.run)}"` : ""} title="${esc(h.run ? tx("Show the run") : tx("Open the factory"))}">${esc(factoryLabel(h.factory))}</button> ${esc(cameWhy(h))}</span></div>`);
  const plugins = evc.plugins.get(e.id) ?? [];
  if (plugins.length) lines.push(`<div class="ev-did"><span class="ev-dot good"></span><span>${esc(tx("Plugins that heard it: {names}", { names: plugins.map(pluginLabel).join(", ") }))}</span></div>`);
  if (!e.heard.length) lines.push(`<div class="ev-did"><span class="ev-dot off"></span><span>${tx("No factory listened to it.")}</span></div>`);
  return lines.join("");
}

function detailHtml(e) {
  const text = JSON.stringify(e.data, null, 2) ?? "null";
  return `<div class="ev-more"><div class="ev-who">${whoHtml(e)}</div>
    <div class="ev-json"><button type="button" class="tk-btn ev-copy" data-evact="copy">${tx("Copy")}</button><pre>${highlightCode(text, "json") ?? esc(text)}</pre></div></div>`;
}

const atEnd = (el) => el.scrollTop + el.clientHeight >= el.scrollHeight - 24;
function toEnd() {
  const el = $("ev-list");
  el.scrollTop = el.scrollHeight;
  if (evc.unseen) { evc.unseen = 0; renderUnseen(); }
}

// ---------- opening, closing, size ----------
function setEventConsole(open) {
  evc.open = open;
  $("event-console").classList.toggle("hidden", !open);
  $("events-resizer").classList.toggle("hidden", !open);
  try { localStorage.setItem("paw.events", open ? "1" : "0"); } catch {}
  if (!open) return;
  // Names, topics and who listens come from the factories.
  if (!factoryState.loaded) loadFactories().then(renderEventConsole);
  renderEventConsole();
  reloadEvents();
}
const toggleEventConsole = () => setEventConsole(!evc.open);

/** Open it at a topic or pattern (none: all). */
function showEvents(topic = null) {
  // (The topic doesn't go along to the main window.)
  if (DETACHED) { tauriInvoke("main_window_action", { id: "show-events" }).catch(() => {}); return; }
  evc.topic = topic && topic !== "*" ? topic : null;
  evc.filter = $("ev-filter").value = "";
  setEventConsole(true);
}

const EVENTS_H = { min: 120, normal: 260 };
function setEventsHeight(h, save = true) {
  // The tabs keep some room.
  const max = Math.max(EVENTS_H.min, Math.floor(window.innerHeight * 0.7));
  const px = Math.round(Math.min(max, Math.max(EVENTS_H.min, h)));
  document.querySelector(".app").style.setProperty("--events-h", px + "px");
  if (save) try { localStorage.setItem("paw.eventsHeight", String(px)); } catch {}
  return px;
}

function initEventConsole() {
  // A tab's own window has none: the main window's shows everything.
  if (DETACHED) return;
  try { const h = Number(localStorage.getItem("paw.eventsHeight")); if (h) setEventsHeight(h, false); } catch {}
  makeResizer($("events-resizer"), (_x, y) => $("event-console").getBoundingClientRect().bottom - y, setEventsHeight, () => setEventsHeight(EVENTS_H.normal), "row");

  listen("paw:event_heard", ({ payload }) => { if (payload?.heard) eventHeard(payload.event, payload.heard); });
  // Another background process: its events start over.
  listen("daemon:up", () => reloadEvents({ fresh: true }));
  // Triggers changed, paused or resumed: who listens.
  listen("factory:triggers", () => { if (evc.open) renderTopics(); });

  $("ev-close").onclick = () => setEventConsole(false);
  $("ev-clear").onclick = () => { evc.after = evc.events.at(-1)?.id ?? 0; evc.shown.clear(); renderEventConsole(); };
  $("ev-new").onclick = toEnd;
  $("ev-filter").addEventListener("input", (e) => { evc.filter = e.target.value.trim().toLowerCase(); renderEvents(); });
  $("ev-filter").addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || !e.target.value) return;
    e.stopPropagation();
    e.target.value = evc.filter = "";
    renderEvents();
  });
  $("ev-topics").addEventListener("click", (e) => {
    const b = e.target.closest("[data-topic]");
    if (!b) return;
    evc.topic = b.dataset.topic || null;
    renderEventConsole();
  });
  $("ev-list").addEventListener("scroll", () => { if (evc.unseen && atEnd($("ev-list"))) { evc.unseen = 0; renderUnseen(); } });
  // An event's data is drawn when it's opened.
  $("ev-list").addEventListener("toggle", (e) => {
    const id = Number(e.target.dataset?.ev), ev = evc.events.find((x) => x.id === id);
    if (!ev) return;
    if (!e.target.open) { evc.shown.delete(id); return; }
    evc.shown.add(id);
    if (e.target.querySelector(".ev-more")) return;
    e.target.insertAdjacentHTML("beforeend", detailHtml(ev));
    e.target.scrollIntoView({ block: "nearest" });
  }, true);
  $("event-console").addEventListener("click", async (e) => {
    const f = e.target.closest("[data-factory]");
    if (f) {
      const F = await openFactory(f.dataset.factory);
      if (F?.factory && f.dataset.run) { F.factory.run = f.dataset.run; saveWorkspaceSoon(); renderFactoryTabs(); }
      return;
    }
    const b = e.target.closest("[data-evact]");
    if (!b) return;
    if (b.dataset.evact === "again") reloadEvents();
    if (b.dataset.evact === "uncleared") { evc.after = 0; renderEventConsole(); }
    if (b.dataset.evact === "copy") {
      const ev = evc.events.find((x) => x.id === Number(b.closest("[data-ev]").dataset.ev));
      if (!ev) return;
      await copyText(JSON.stringify(ev.data, null, 2) ?? "null");
      b.textContent = tx("Copied");
      setTimeout(() => { b.textContent = tx("Copy"); }, 1200);
    }
  });
}

/** As it was when Paw was last open (the background process is there now). */
function restoreEventConsole() {
  try { if (localStorage.getItem("paw.events") === "1") setEventConsole(true); } catch {}
}
