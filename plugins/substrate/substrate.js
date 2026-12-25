// Agent Substrate in a tab: worker pools and how busy they are, actors
// (sandboxes), templates, atespaces, snapshots, and what happened.
//
// Paw reads the cluster (paw.cluster, with the user's kubectl) every few
// seconds and finds what changed; this page asks for that and shows it. It
// can't change anything in the cluster.
"use strict";

const EVERY = 3000;
const LANG = ["de", "tr"].includes(paw.language) ? paw.language : "en";
// English → [German, Turkish].
const WORDS = {
  "Overview": ["Übersicht", "Genel bakış"], "Workers": ["Worker", "İşçiler"], "Actors": ["Actors", "Aktörler"], "Templates": ["Templates", "Şablonlar"],
  "Atespaces": ["Atespaces", "Atespace'ler"], "Snapshots": ["Snapshots", "Anlık görüntüler"], "Activity": ["Aktivität", "Etkinlik"],
  "All atespaces": ["Alle Atespaces", "Tüm atespace'ler"], "Cluster": ["Cluster", "Küme"], "Atespace": ["Atespace", "Atespace"],
  "Workers ready": ["Worker bereit", "Hazır işçiler"], "Workers busy": ["Worker beschäftigt", "Meşgul işçiler"], "Actors running": ["Actors laufen", "Çalışan aktörler"], "Templates ready": ["Templates bereit", "Hazır şablonlar"],
  "{n} asleep": ["{n} schlafen", "{n} uyuyor"], "{n} crashed": ["{n} abgestürzt", "{n} çöktü"], "{n} failed": ["{n} fehlgeschlagen", "{n} başarısız"], "{n} preparing": ["{n} in Vorbereitung", "{n} hazırlanıyor"],
  "{n} pools": ["{n} Pools", "{n} havuz"], "1 pool": ["1 Pool", "1 havuz"], "with an actor running": ["mit laufendem Actor", "çalışan aktörü olan"], "none asleep": ["keiner schläft", "uyuyan yok"], "all prepared": ["alle vorbereitet", "hepsi hazır"], "none yet": ["noch keine", "henüz yok"],
  "Actors over time": ["Actors im Zeitverlauf", "Zaman içinde aktörler"], "Running": ["Laufen", "Çalışan"], "Asleep": ["Schlafen", "Uyuyan"], "Collecting: the chart starts when Paw first looks at a cluster.": ["Wird gesammelt: Das Diagramm beginnt, wenn Paw zum ersten Mal auf einen Cluster schaut.", "Toplanıyor: grafik, Paw bir kümeye ilk baktığında başlar."],
  "Worker pools": ["Worker-Pools", "İşçi havuzları"], "Latest activity": ["Letzte Aktivität", "Son etkinlik"], "All activity": ["Alle Aktivität", "Tüm etkinlik"],
  "{ready} of {wanted} workers ready": ["{ready} von {wanted} Workern bereit", "{wanted} işçiden {ready} hazır"], "No worker pools.": ["Keine Worker-Pools.", "İşçi havuzu yok."], "No workers.": ["Keine Worker.", "İşçi yok."],
  "Worker": ["Worker", "İşçi"], "State": ["Zustand", "Durum"], "CPU reserved": ["CPU reserviert", "Ayrılan CPU"], "Memory reserved": ["Speicher reserviert", "Ayrılan bellek"], "Node": ["Node", "Düğüm"], "Age": ["Alter", "Yaş"],
  "Actor": ["Actor", "Aktör"], "For": ["Für", "Kimin için"], "Template": ["Template", "Şablon"], "Changed": ["Geändert", "Değişti"], "Image": ["Image", "İmaj"], "CPU": ["CPU", "CPU"], "Memory": ["Speicher", "Bellek"], "Prepared in": ["Vorbereitet in", "Hazırlanma süresi"],
  "Snapshot": ["Snapshot", "Anlık görüntü"], "Scope": ["Geltungsbereich", "Kapsam"], "Keeps": ["Enthält", "Sakladığı"], "Of": ["Von", "Kaynağı"],
  "No actors right now. They come and go with the work.": ["Gerade keine Actors. Sie kommen und gehen mit der Arbeit.", "Şu anda aktör yok. İşle birlikte gelip giderler."], "No templates.": ["Keine Templates.", "Şablon yok."], "No atespaces.": ["Keine Atespaces.", "Atespace yok."], "No snapshots.": ["Keine Snapshots.", "Anlık görüntü yok."],
  "Nothing matches.": ["Nichts passt.", "Eşleşen yok."], "Nothing has happened yet.": ["Noch ist nichts passiert.", "Henüz bir şey olmadı."],
  "Filter": ["Filtern", "Filtrele"], "Everything": ["Alles", "Her şey"], "Workers and pools": ["Worker und Pools", "İşçiler ve havuzlar"], "All states": ["Alle Zustände", "Tüm durumlar"],
  "Live": ["Live", "Canlı"], "Seen {ago} ago": ["Stand vor {ago}", "{ago} önce görüldü"], "Reading the cluster…": ["Der Cluster wird gelesen…", "Küme okunuyor…"], "Can't read Substrate": ["Substrate kann nicht gelesen werden", "Substrate okunamıyor"],
  "Paw can't read the cluster right now: {error}": ["Paw kann den Cluster gerade nicht lesen: {error}", "Paw şu anda kümeyi okuyamıyor: {error}"], "Not everything can be read. {error}": ["Nicht alles kann gelesen werden. {error}", "Her şey okunamıyor. {error}"],
  "Today": ["Heute", "Bugün"], "a template's start": ["Start eines Templates", "bir şablonun başlangıcı"], "template {name}": ["Template {name}", "{name} şablonu"], "actor {name}": ["Actor {name}", "{name} aktörü"],
  // States
  "running": ["läuft", "çalışıyor"], "asleep": ["schläft", "uyuyor"], "waking": ["wacht auf", "uyanıyor"], "falling asleep": ["schläft ein", "uykuya dalıyor"], "going back": ["geht zurück", "geri dönüyor"], "crashed": ["abgestürzt", "çöktü"], "being deleted": ["wird gelöscht", "siliniyor"],
  "free": ["frei", "boş"], "busy": ["beschäftigt", "meşgul"], "draining": ["wird geleert", "boşaltılıyor"], "unavailable": ["nicht verfügbar", "kullanılamıyor"], "ready": ["bereit", "hazır"], "preparing": ["in Vorbereitung", "hazırlanıyor"], "failed": ["fehlgeschlagen", "başarısız"], "saving": ["wird gespeichert", "kaydediliyor"], "unknown": ["unbekannt", "bilinmiyor"],
  "every atespace": ["alle Atespaces", "tüm atespace'ler"], "its atespace": ["sein Atespace", "kendi atespace'i"], "memory": ["Arbeitsspeicher", "bellek"], "files": ["Dateien", "dosyalar"], "volumes": ["Volumes", "birimler"],
  // What happened: {x} is the thing's name
  "Actor {x} was made": ["Actor {x} wurde erstellt", "{x} aktörü oluşturuldu"], "Actor {x} is running": ["Actor {x} läuft", "{x} aktörü çalışıyor"], "Actor {x} went to sleep": ["Actor {x} ist eingeschlafen", "{x} aktörü uyudu"], "Actor {x} is waking": ["Actor {x} wacht auf", "{x} aktörü uyanıyor"], "Actor {x} is falling asleep": ["Actor {x} schläft ein", "{x} aktörü uykuya dalıyor"],
  "Actor {x} goes back to a snapshot": ["Actor {x} geht zu einem Snapshot zurück", "{x} aktörü bir anlık görüntüye dönüyor"], "Actor {x} crashed": ["Actor {x} ist abgestürzt", "{x} aktörü çöktü"], "Actor {x} is being deleted": ["Actor {x} wird gelöscht", "{x} aktörü siliniyor"], "Actor {x} was deleted": ["Actor {x} wurde gelöscht", "{x} aktörü silindi"],
  "Actor {x} woke and went back to sleep": ["Actor {x} ist aufgewacht und wieder eingeschlafen", "{x} aktörü uyandı ve yeniden uyudu"], "Actor {x} slept and woke again": ["Actor {x} hat geschlafen und ist wieder aufgewacht", "{x} aktörü uyudu ve yeniden uyandı"],
  "Template {x} was added": ["Template {x} wurde hinzugefügt", "{x} şablonu eklendi"], "Template {x} is ready": ["Template {x} ist bereit", "{x} şablonu hazır"], "Template {x} failed": ["Template {x} ist fehlgeschlagen", "{x} şablonu başarısız oldu"], "Template {x} is being prepared": ["Template {x} wird vorbereitet", "{x} şablonu hazırlanıyor"], "Template {x} was deleted": ["Template {x} wurde gelöscht", "{x} şablonu silindi"],
  "Worker {x} joined": ["Worker {x} ist dazugekommen", "{x} işçisi katıldı"], "Worker {x} is active": ["Worker {x} ist aktiv", "{x} işçisi etkin"], "Worker {x} is draining": ["Worker {x} wird geleert", "{x} işçisi boşaltılıyor"], "Worker {x} is unavailable": ["Worker {x} ist nicht verfügbar", "{x} işçisi kullanılamıyor"], "Worker {x} left": ["Worker {x} ist weg", "{x} işçisi ayrıldı"],
  "Pool {x} was added": ["Pool {x} wurde hinzugefügt", "{x} havuzu eklendi"], "Pool {x} was deleted": ["Pool {x} wurde gelöscht", "{x} havuzu silindi"], "Pool {x} changed from {from} to {to} workers": ["Pool {x}: statt {from} jetzt {to} Worker", "{x} havuzu {from} işçiden {to} işçiye geçti"],
  "Snapshot {x} was saved": ["Snapshot {x} wurde gespeichert", "{x} anlık görüntüsü kaydedildi"], "Snapshot {x} was deleted": ["Snapshot {x} wurde gelöscht", "{x} anlık görüntüsü silindi"], "Atespace {x} was added": ["Atespace {x} wurde hinzugefügt", "{x} atespace'i eklendi"], "Atespace {x} was deleted": ["Atespace {x} wurde gelöscht", "{x} atespace'i silindi"],
};
const t = (en, vars = {}) => (LANG === "en" ? en : WORDS[en]?.[LANG === "de" ? 0 : 1] ?? en).replace(/\{(\w+)\}/g, (m, k) => (k in vars ? vars[k] : m));

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const DASH = `<span class="dim">–</span>`;

/** 45 s, 12 min, 3 h, 5 d. */
function span(ms) {
  const s = Math.max(0, Math.round(ms / 1000));
  return s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min` : s < 172800 ? `${Math.floor(s / 3600)} h` : `${Math.floor(s / 86400)} d`;
}
const ago = (at) => (at ? span(Date.now() - at) : "–");
const clock = (at) => new Date(at).toLocaleTimeString(LANG, { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
const cores = (milli) => `${+(milli / 1000).toFixed(2)}`;
const bytes = (n) => (n >= 2 ** 30 ? `${+(n / 2 ** 30).toFixed(1)} GiB` : `${Math.round(n / 2 ** 20)} MiB`);
/** An image without its registry's path, its digest cut short. */
const image = (i) => String(i).replace(/^.*\//, "").replace(/@sha256:([0-9a-f]{8})[0-9a-f]*$/, " @$1");

// ---------- what Paw said ----------

let ctx = null;
let data = null;    // the last answer: { context, since, at, error, errors, view }
let events = [], samples = [];
let failed = "";    // why there's no answer at all
let contexts = [];
let ui = { view: "overview", context: "", space: "", find: "", kind: "", state: "" };
let shown = true, timer = 0, turn = 0;

const list = (k) => data?.view?.[k] ?? [];
const inSpace = (x) => !ui.space || x.space === ui.space;
const actors = () => list("actors").filter(inSpace);
const templates = () => list("templates").filter(inSpace);
const tags = () => list("tags").filter(inSpace);
const busy = (w) => w.used.actors > 0;

async function ask() {
  clearTimeout(timer);
  const mine = ++turn;
  try {
    const same = data && (!ui.context || data.context === ui.context);
    const r = await paw.cluster.substrate({ context: ui.context, events: same ? events.at(-1)?.seq ?? 0 : 0, samples: same ? samples.at(-1)?.[0] ?? 0 : 0 });
    if (mine !== turn) return;
    if (!data || r.context !== data.context || r.since !== data.since) {
      events = [];
      samples = [];
      // Paw started again: what came is only what's newer than we knew.
      if (same) { data = null; return ask(); }
    }
    data = r;
    events = events.concat(r.events).slice(-1000);
    samples = samples.concat(r.samples).slice(-2400);
    failed = "";
  } catch (e) {
    if (mine !== turn) return;
    failed = String(e?.message ?? e);
  }
  draw();
  if (shown) timer = setTimeout(ask, EVERY);
}

// ---------- states ----------

const STATES = {
  running: ["good", "running"], suspended: ["rest", "asleep"], resuming: ["move", "waking"], suspending: ["move", "falling asleep"], reverting: ["move", "going back"], crashed: ["bad", "crashed"], deleting: ["move", "being deleted"],
  free: ["rest", "free"], busy: ["good", "busy"], draining: ["move", "draining"], unavailable: ["bad", "unavailable"],
  ready: ["good", "ready"], preparing: ["move", "preparing"], failed: ["bad", "failed"], saving: ["move", "saving"],
};
const state = (s) => { const [c, w] = STATES[s] ?? ["rest", s || "unknown"]; return `<span class="st"><span class="dot ${c}"></span>${esc(t(w))}</span>`; };
const workerState = (w) => (w.state === "active" ? (busy(w) ? "busy" : "free") : w.state);

// ---------- the views ----------

function table(heads, rows, none) {
  if (!rows.length) return `<div class="empty">${none}</div>`;
  const cls = (h) => (h[0] === "#" ? ` class="num"` : "");
  return `<div class="scroll"><table><thead><tr>${heads.map((h) => `<th${cls(h)}>${esc(t(h.replace(/^#/, "")))}</th>`).join("")}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c, i) => `<td${cls(heads[i])}>${c}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`;
}
const follow = (name, text = name) => `<button class="link" data-follow="${esc(name)}">${esc(text)}</button>`;
const forWhat = (x) => (x.for ? `${esc(x.for.factory)} › ${esc(x.for.node)}` : "");

function meter(used, room, text) {
  const part = room ? Math.min(1, used / room) : 0;
  return `<span class="meter"><i style="width:${used ? Math.max(4, part * 100) : 0}%"></i></span>${esc(text)}`;
}

function workerTable(ws) {
  return table(["Worker", "State", "Actors", "CPU reserved", "Memory reserved", "Node", "#Age"], ws.map((w) => [
    follow(w.pod || w.name), state(workerState(w)),
    `${w.used.actors} <span class="dim">/ ${w.room.actors}</span>`,
    meter(w.used.cpu, w.room.cpu, `${cores(w.used.cpu)} / ${cores(w.room.cpu)}`),
    meter(w.used.memory, w.room.memory, `${bytes(w.used.memory)} / ${bytes(w.room.memory)}`),
    esc(w.node || "–"), ago(w.created)]), esc(t("No workers.")));
}

function poolsHtml() {
  const pools = list("pools").slice();
  // Workers of a pool that can't be read (or isn't there any more) still count.
  for (const w of list("workers")) if (!pools.some((p) => p.name === w.pool && p.space === w.space)) pools.push({ name: w.pool || "–", space: w.space, classes: w.classes ?? [] });
  if (!pools.length) return `<div class="empty">${esc(t("No worker pools."))}</div>`;
  return pools.map((p) => {
    const ws = list("workers").filter((w) => (w.pool || "–") === p.name && w.space === p.space);
    const ready = p.wanted == null ? "" : `<span${p.ready < p.wanted ? "" : ` class="dim"`}>${esc(t("{ready} of {wanted} workers ready", p))}</span>`;
    return `<div class="pool"><div class="head"><b>${esc(p.name)}</b><span class="dim">${esc([p.space, ...(p.classes ?? [])].filter(Boolean).join(" · "))}</span>${ready}</div>${p.problem ? `<div class="err">${esc(p.problem)}</div>` : ""}${workerTable(ws)}</div>`;
  }).join("");
}

function tile(view, label, n, of, sub) {
  return `<button class="tile" data-view="${view}"><div class="l">${esc(t(label))}</div><div class="n">${n}${of == null ? "" : ` <small>/ ${of}</small>`}</div><div class="s">${esc(sub)}&nbsp;</div></button>`;
}

function overview() {
  const ws = list("workers"), ps = list("pools"), as = actors(), ts = templates();
  const count = (l, s) => l.filter((x) => x.state === s).length;
  const say = (...parts) => parts.filter(([n]) => n).map(([n, text]) => t(text, { n })).join(" · ");
  const wanted = ps.length ? ps.reduce((n, p) => n + p.wanted, 0) : ws.length;
  const up = ws.filter((w) => w.state === "active").length;
  return `<div class="tiles">
    ${tile("workers", "Workers ready", up, wanted, ps.length === 1 ? t("1 pool") : t("{n} pools", { n: ps.length }))}
    ${tile("workers", "Workers busy", ws.filter(busy).length, ws.length, t("with an actor running"))}
    ${tile("actors", "Actors running", count(as, "running"), as.length, say([count(as, "crashed"), "{n} crashed"], [count(as, "suspended"), "{n} asleep"]) || t("none asleep"))}
    ${tile("templates", "Templates ready", count(ts, "ready"), ts.length, say([count(ts, "failed"), "{n} failed"], [count(ts, "preparing"), "{n} preparing"]) || t(ts.length ? "all prepared" : "none yet"))}
    ${tile("spaces", "Atespaces", list("spaces").length, null, list("spaces").map((s) => s.name).join(", "))}
    ${tile("tags", "Snapshots", tags().length, null, "")}
  </div>
  <h2>${esc(t("Actors over time"))}<span class="legend right"><span><i style="background:var(--accent)"></i>${esc(t("Running"))}</span><span><i style="background:var(--dim)"></i>${esc(t("Asleep"))}</span></span></h2>
  ${chart()}
  <h2>${esc(t("Worker pools"))}</h2>${poolsHtml()}
  <h2>${esc(t("Latest activity"))}<button class="link right" data-view="activity">${esc(t("All activity"))}</button></h2>
  ${eventsHtml(wantedEvents("", "").slice(0, 8))}`;
}

function actorsView() {
  const all = actors();
  const l = all.filter((a) => (!ui.state || a.state === ui.state) && matches([a.name, a.template, a.pod, a.for?.factory, a.for?.node]));
  return table(["State", "Actor", "For", "Template", "Worker", "#Changed", "#Age"], l.map((a) => [
    state(a.state) + (a.crash ? `<div class="err">${esc(a.crash)}</div>` : ""), follow(a.name), forWhat(a) || DASH, esc(a.template || "–"), a.pod ? esc(a.pod) : DASH, ago(a.updated), ago(a.created)]),
  esc(t(all.length ? "Nothing matches." : "No actors right now. They come and go with the work.")));
}

function templatesView() {
  const all = templates(), used = new Map();
  for (const a of list("actors")) used.set(`${a.space}/${a.template}`, (used.get(`${a.space}/${a.template}`) ?? 0) + 1);
  const l = all.filter((x) => matches([x.name, ...x.images]));
  return table(["Template", "State", "Image", "#CPU", "#Memory", "#Actors", "#Prepared in", "#Age"], l.map((x) => [
    follow(x.name), state(x.state) + (x.error ? `<div class="err">${esc(x.error)}</div>` : ""), x.images.map((i) => `<span class="mono" title="${esc(i)}">${esc(image(i))}</span>`).join("<br>") || DASH,
    x.cpu ? cores(x.cpu) : DASH, x.memory ? bytes(x.memory) : DASH, used.get(`${x.space}/${x.name}`) ?? 0, x.ready_at ? span(x.ready_at - x.created) : DASH, ago(x.created)]),
  esc(t(all.length ? "Nothing matches." : "No templates.")));
}

function spacesView() {
  const of = (k, s) => list(k).filter((x) => x.space === s.name);
  return table(["Atespace", "#Actors running", "#Actors", "#Templates", "#Snapshots", "#Age"], list("spaces").map((s) => [
    `<b>${esc(s.name)}</b>`, of("actors", s).filter((a) => a.state === "running").length, of("actors", s).length, of("templates", s).length, of("tags", s).length, ago(s.created)]), esc(t("No atespaces.")));
}

const KEEPS = { memory: "memory", rootfs: "files", volumes: "volumes" };
/** What a snapshot is of: many are where a template's actors start. */
const goldenOf = (name) => list("templates").find((x) => x.tag === name);
function tagsView() {
  const all = tags();
  const l = all.filter((x) => matches([x.name, x.actor, goldenOf(x.name)?.name]));
  return table(["Snapshot", "State", "Of", "Scope", "Keeps", "#Age"], l.map((x) => {
    const g = goldenOf(x.name);
    return [`<span class="mono">${esc(x.name)}</span>`, state(x.state), g ? esc(t("template {name}", { name: g.name })) : x.actor ? esc(t("actor {name}", { name: x.actor })) : DASH,
      esc(x.scope === "published" ? t("every atespace") : x.scope === "atespace" ? t("its atespace") : x.scope || "–"), esc(KEEPS[x.keeps] ? t(KEEPS[x.keeps]) : x.keeps || "–"), ago(x.created)];
  }), esc(t(all.length ? "Nothing matches." : "No snapshots.")));
}

// ---------- activity ----------

const TOLD = {
  actor: { made: "Actor {x} was made", running: "Actor {x} is running", suspended: "Actor {x} went to sleep", resuming: "Actor {x} is waking", suspending: "Actor {x} is falling asleep", reverting: "Actor {x} goes back to a snapshot", crashed: "Actor {x} crashed", deleting: "Actor {x} is being deleted", gone: "Actor {x} was deleted", ran: "Actor {x} woke and went back to sleep", woke: "Actor {x} slept and woke again" },
  template: { made: "Template {x} was added", ready: "Template {x} is ready", failed: "Template {x} failed", preparing: "Template {x} is being prepared", gone: "Template {x} was deleted" },
  worker: { made: "Worker {x} joined", active: "Worker {x} is active", draining: "Worker {x} is draining", unavailable: "Worker {x} is unavailable", gone: "Worker {x} left" },
  pool: { made: "Pool {x} was added", gone: "Pool {x} was deleted", scaled: "Pool {x} changed from {from} to {to} workers" },
  tag: { made: "Snapshot {x} was saved", gone: "Snapshot {x} was deleted" },
  space: { made: "Atespace {x} was added", gone: "Atespace {x} was deleted" },
};
const LOOK = { running: "good", active: "good", ready: "good", woke: "good", crashed: "bad", failed: "bad", unavailable: "bad", resuming: "move", suspending: "move", reverting: "move", deleting: "move", draining: "move", preparing: "move", scaled: "move" };
const nameOf = (e) => (e.kind === "worker" && e.pod) || e.name;

/** What happened, as text ({x} filled in by `name`). */
function told(e, name = nameOf(e)) {
  return t(TOLD[e.kind]?.[e.what] ?? `${e.kind} {x}: ${e.what}`, { x: name, from: e.from, to: e.to });
}
function about(e) {
  return [e.for ? `${e.for.factory} › ${e.for.node}` : "", e.kind === "actor" && e.pod && ["running", "woke"].includes(e.what) ? e.pod : "", e.crash || e.error || "",
    e.kind === "tag" && goldenOf(e.name) ? t("template {name}", { name: goldenOf(e.name).name }) : ""].filter(Boolean).join(" · ");
}

const KINDS = { actor: ["actor"], worker: ["worker", "pool"], template: ["template"], tag: ["tag"], space: ["space"] };
/** The newest first. */
function wantedEvents(find, kind) {
  const f = find.trim().toLowerCase();
  return events.filter((e) => (!ui.space || e.kind === "worker" || e.kind === "pool" || (e.kind === "space" ? e.name : e.space) === ui.space)
    // A template that's ready says it already: its start was saved.
    && (kind ? KINDS[kind]?.includes(e.kind) : !(e.kind === "tag" && e.what === "made" && goldenOf(e.name))) && (!f || `${told(e)} ${about(e)} ${e.name}`.toLowerCase().includes(f))).sort((a, b) => b.at - a.at || b.seq - a.seq);
}

function eventsHtml(l) {
  if (!l.length) return `<div class="empty">${esc(t(events.length ? "Nothing matches." : "Nothing has happened yet."))}</div>`;
  let day = "";
  return `<ul class="events">${l.map((e) => {
    const d = new Date(e.at), is = d.toDateString();
    const head = is !== day ? `<li class="day">${esc(is === new Date().toDateString() ? t("Today") : d.toLocaleDateString(LANG, { weekday: "long", day: "numeric", month: "long" }))}</li>` : "";
    day = is;
    const more = about(e);
    // The name leads to everything that happened to it.
    const said = esc(told(e, "\u0001")).replace("\u0001", follow(nameOf(e)));
    return `${head}<li><span class="t">${clock(e.at)}</span><span class="dot ${LOOK[e.what] ?? "rest"}"></span><span class="w">${said}${more ? ` <span class="dim">· ${esc(more)}</span>` : ""}</span></li>`;
  }).join("")}</ul>`;
}

// ---------- the chart ----------

const H = 132, LEFT = 26, BOTTOM = 18, TOP = 8;
const HOUR = 3600e3;
let plot = null; // what the pointer reads

function chart() {
  const now = data?.at ?? Date.now();
  const s = samples.filter((p) => p[0] >= now - HOUR);
  plot = null;
  if (s.length < 2) return `<div class="empty">${esc(t("Collecting: the chart starts when Paw first looks at a cluster."))}</div>`;
  const w = Math.max(240, $("main").clientWidth - 28);
  const from = Math.min(s[0][0], now - 60e3);
  const top = Math.max(2, ...s.map((p) => Math.max(p[1], p[2])));
  const step = Math.max(1, Math.ceil(top / 3)), max = Math.ceil(top / step) * step;
  const x = (at) => LEFT + ((at - from) / (now - from)) * (w - LEFT - 6);
  const y = (n) => TOP + (1 - n / max) * (H - TOP - BOTTOM);
  // A count holds until the next look; where Paw didn't look, there's no line.
  const path = (k) => s.map((p, i) => (i && p[0] - s[i - 1][0] < 60e3 ? `H${x(p[0]).toFixed(1)}V${y(p[k]).toFixed(1)}` : `M${x(p[0]).toFixed(1)} ${y(p[k]).toFixed(1)}`)).join("");
  let grid = "";
  for (let n = 0; n <= max; n += step) grid += `<line x1="${LEFT}" x2="${w - 6}" y1="${y(n)}" y2="${y(n)}" stroke="var(--border)"/><text x="${LEFT - 7}" y="${y(n) + 4}" text-anchor="end">${n}</text>`;
  const mid = from + (now - from) / 2, short = (at) => new Date(at).toLocaleTimeString(LANG, { hour: "2-digit", minute: "2-digit", ...(now - from < 6e5 ? { second: "2-digit" } : {}), hour12: false });
  plot = { s, x, y, w };
  return `<svg id="chart" viewBox="0 0 ${w} ${H}" preserveAspectRatio="none" role="img" aria-label="${esc(t("Actors over time"))}">${grid}
    <text x="${LEFT}" y="${H - 3}">${short(from)}</text><text x="${x(mid)}" y="${H - 3}" text-anchor="middle">${short(mid)}</text><text x="${w - 6}" y="${H - 3}" text-anchor="end">${short(now)}</text>
    <path d="${path(2)}" fill="none" stroke="var(--dim)" stroke-width="2" stroke-linejoin="round"/><path d="${path(1)}" fill="none" stroke="var(--accent)" stroke-width="2" stroke-linejoin="round"/>
    <line id="cross" y1="${TOP}" y2="${H - BOTTOM}" stroke="var(--dim)" stroke-width="1" visibility="hidden"/></svg>`;
}

function hover(e) {
  const svg = e.target.closest?.("#chart"), tip = $("tip");
  if (!svg || !plot) { tip.hidden = true; $("cross")?.setAttribute("visibility", "hidden"); return; }
  const r = svg.getBoundingClientRect(), at = (e.clientX - r.left) * (plot.w / r.width);
  const p = plot.s.reduce((a, b) => (Math.abs(plot.x(b[0]) - at) < Math.abs(plot.x(a[0]) - at) ? b : a));
  const c = $("cross");
  c.setAttribute("x1", plot.x(p[0])); c.setAttribute("x2", plot.x(p[0])); c.setAttribute("visibility", "visible");
  tip.innerHTML = `<span class="dim">${clock(p[0])}</span><br>${esc(t("Running"))}: ${p[1]}<br>${esc(t("Asleep"))}: ${p[2]}<br>${esc(t("Workers busy"))}: ${p[4]} / ${p[5]}`;
  tip.hidden = false;
  tip.style.left = `${Math.min(e.clientX + 12, innerWidth - tip.offsetWidth - 8)}px`;
  tip.style.top = `${Math.max(8, e.clientY - tip.offsetHeight - 10)}px`;
}

// ---------- drawing ----------

const VIEWS = { overview: ["Overview", overview], workers: ["Workers", poolsHtml, () => list("workers").length], actors: ["Actors", actorsView, () => actors().length], templates: ["Templates", templatesView, () => templates().length],
  spaces: ["Atespaces", spacesView, () => list("spaces").length], tags: ["Snapshots", tagsView, () => tags().length], activity: ["Activity", () => eventsHtml(wantedEvents(ui.find, ui.kind).slice(0, 500))] };
const FILTERED = ["actors", "templates", "tags", "activity"];
const matches = (what) => { const f = ui.find.trim().toLowerCase(); return !f || what.some((x) => x && String(x).toLowerCase().includes(f)); };

/** Put html in el if it's another; what you selected or point at stays till then. */
const was = new WeakMap();
function put(el, html) {
  if (was.get(el) === html) return;
  was.set(el, html);
  const focused = document.activeElement, key = el.contains(focused) ? Object.entries(focused.dataset)[0] : null;
  el.innerHTML = html;
  if (key) [...el.querySelectorAll(`[data-${key[0]}]`)].find((b) => b.dataset[key[0]] === key[1])?.focus({ preventScroll: true });
}
const options = (l, now) => l.map(([v, text]) => `<option value="${esc(v)}"${v === now ? " selected" : ""}>${esc(text)}</option>`).join("");

function draw(now = false) {
  if (!ctx) return;
  // Not under text you're selecting.
  const sel = getSelection();
  if (!now && sel && !sel.isCollapsed && $("main").contains(sel.anchorNode)) return;
  const spaces = list("spaces").map((s) => s.name);
  if (ui.space && data?.view?.spaces && !spaces.includes(ui.space)) ui.space = "";
  const names = [...new Set([data?.context ?? ui.context, ...contexts].filter(Boolean))];
  $("context").hidden = !names.length;
  put($("context"), options(names.map((c) => [c, c]), ui.context || data?.context));
  $("space").hidden = spaces.length < 2;
  put($("space"), options([["", t("All atespaces")], ...spaces.map((s) => [s, s])], ui.space));
  put($("nav"), Object.entries(VIEWS).map(([k, [label, , n]]) => `<button role="tab" data-view="${k}" aria-selected="${k === ui.view}">${esc(t(label))}${n && data?.view ? `<b>${n()}</b>` : ""}</button>`).join(""));
  const error = failed || data?.error || "", part = Object.values(data?.errors ?? {})[0];
  const seen = !!data?.view;
  $("note").hidden = !seen || !(error || part);
  put($("note"), esc(error ? t("Paw can't read the cluster right now: {error}", { error }) : part ? t("Not everything can be read. {error}", { error: part }) : ""));
  put($("live"), !seen ? "" : error ? esc(t("Seen {ago} ago", { ago: ago(data.at) })) : `<span class="st"><span class="dot good"></span>${esc(t("Live"))}</span>`);
  $("filters").hidden = !seen || !FILTERED.includes(ui.view);
  $("kind").hidden = !["activity", "actors"].includes(ui.view);
  put($("kind"), ui.view === "actors" ? options([["", t("All states")], ...["running", "suspended", "crashed"].map((s) => [s, t(STATES[s][1])])], ui.state)
    : options([["", t("Everything")], ["actor", t("Actors")], ["worker", t("Workers and pools")], ["template", t("Templates")], ["tag", t("Snapshots")], ["space", t("Atespaces")]], ui.kind));
  put($("main"), seen ? VIEWS[ui.view][1]() : error ? `<div class="big"><b>${esc(t("Can't read Substrate"))}</b>${esc(error)}</div>` : `<div class="big">${esc(t("Reading the cluster…"))}</div>`);
  if (!$("chart")) $("tip").hidden = true;
  ctx.setStatus(seen && !error ? `${data.context} · ${t("Actors running")}: ${actors().filter((a) => a.state === "running").length}` : data?.context ?? "");
}

function go(view, more = {}) {
  ui = { ...ui, view, find: "", ...more };
  $("find").value = ui.find;
  keep();
  draw(true);
  $("main").scrollTop = 0;
}
const keep = () => ctx.setState({ view: ui.view, context: ui.context, space: ui.space });

// ---------- for Paw Agent ----------

function toolOverview() {
  if (!data?.view) throw new Error(failed || data?.error || "The cluster hasn't been read yet.");
  const iso = (at) => (at ? new Date(at).toISOString() : null);
  const cut = (l) => l.slice(0, 100);
  return {
    context: data.context, seen_at: iso(data.at), error: failed || data.error || undefined, not_readable: Object.keys(data.errors ?? {}).length ? data.errors : undefined,
    pools: list("pools").map((p) => ({ name: p.name, namespace: p.space, workers_wanted: p.wanted, workers_ready: p.ready, classes: p.classes, problem: p.problem ?? undefined })),
    workers: cut(list("workers")).map((w) => ({ pod: w.pod, pool: w.pool, node: w.node, state: w.state, busy: busy(w), reserved: w.used, capacity: w.room })),
    atespaces: list("spaces").map((s) => s.name),
    actors: cut(list("actors")).map((a) => ({ name: a.name, atespace: a.space, state: a.state, for: a.for ?? undefined, template: a.template, worker: a.pod ?? undefined, crash: a.crash ?? undefined, created: iso(a.created), changed: iso(a.updated) })),
    actors_total: list("actors").length,
    templates: cut(list("templates")).map((x) => ({ name: x.name, atespace: x.space, state: x.state, error: x.error || undefined, images: x.images, cpu_millicores: x.cpu, memory_bytes: x.memory })),
    snapshots: list("tags").length,
  };
}
function toolActivity({ limit, find } = {}) {
  const l = events.filter((e) => !find || JSON.stringify(e).toLowerCase().includes(String(find).toLowerCase())).sort((a, b) => b.at - a.at).slice(0, Math.min(300, Math.max(1, +limit || 50)));
  return { context: data?.context, watched_since: data ? new Date(data.since).toISOString() : null, events: l.map((e) => ({ at: new Date(e.at).toISOString(), kind: e.kind, what: e.what, name: nameOf(e), for: e.for, worker: e.kind === "actor" ? e.pod : undefined, problem: e.crash || e.error, from: e.from, to: e.to })) };
}

// ---------- start ----------

function colors(th) {
  const st = document.documentElement.style;
  for (const k of ["fg", "bg", "accent", "dim", "border", "green", "red", "yellow", "mono"]) st.setProperty(`--${k}`, th[k]);
  st.setProperty("--soft", `color-mix(in srgb, ${th.fg} 6%, transparent)`);
  // Paw's theme may be dark on a light system: what the browser draws goes by its text.
  const g = document.createElement("canvas").getContext("2d");
  g.fillStyle = th.fg;
  g.fillRect(0, 0, 1, 1);
  const [r, gr, b] = g.getImageData(0, 0, 1, 1).data;
  st.colorScheme = r + gr + b > 382 ? "dark" : "light";
}

paw.tab("substrate", {}, (c) => {
  ctx = c;
  document.documentElement.lang = LANG;
  colors(ctx.theme);
  const s = ctx.state ?? {};
  ui = { ...ui, view: VIEWS[s.view] ? s.view : "overview", context: String(s.context ?? ""), space: String(s.space ?? "") };
  $("context").setAttribute("aria-label", t("Cluster"));
  $("space").setAttribute("aria-label", t("Atespace"));
  $("find").placeholder = t("Filter");
  document.addEventListener("click", (e) => {
    const b = e.target.closest("[data-view], [data-follow]");
    if (!b || !getSelection().isCollapsed) return;
    if (b.dataset.view) go(b.dataset.view);
    else go("activity", { find: b.dataset.follow, kind: "" });
  });
  $("find").addEventListener("input", () => { ui.find = $("find").value; draw(true); });
  $("kind").addEventListener("change", () => { ui[ui.view === "actors" ? "state" : "kind"] = $("kind").value; draw(true); });
  $("space").addEventListener("change", () => { ui.space = $("space").value; keep(); draw(true); });
  $("context").addEventListener("change", () => {
    ui = { ...ui, context: $("context").value, space: "" };
    data = null; events = []; samples = []; failed = "";
    keep();
    draw(true);
    ask();
  });
  document.addEventListener("pointermove", hover);
  document.addEventListener("pointerleave", () => { $("tip").hidden = true; });
  ctx.on("resize", () => draw());
  ctx.on("visible", (on) => {
    if (on === shown) return;
    shown = on;
    if (on) ask(); else clearTimeout(timer);
  });
  ctx.tool("overview", toolOverview);
  ctx.tool("activity", toolActivity);
  paw.cluster.contexts().then((r) => { contexts = r.contexts; draw(); }, () => {});
  draw();
  ask();
});
