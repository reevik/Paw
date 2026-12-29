// A Kubernetes cluster in a tab: what needs attention, every kind of resource,
// one resource's description, YAML and logs, and changing them.
//
// Paw reads the cluster with the user's kubectl (paw.kube). A change goes to
// Paw too: it finds out what would happen, shows it in its own dialog, and
// does it after a yes. This page only asks.
"use strict";

const EVERY = 4000, LOGS_EVERY = 2500;
const LANG = ["de", "tr"].includes(paw.language) ? paw.language : "en";
// English → [German, Turkish].
const WORDS = {
  "Overview": ["Übersicht", "Genel bakış"], "Workloads": ["Workloads", "İş yükleri"], "Network": ["Netzwerk", "Ağ"], "Configuration": ["Konfiguration", "Yapılandırma"], "Storage": ["Speicher", "Depolama"], "Cluster": ["Cluster", "Küme"], "Access": ["Zugriff", "Erişim"], "Custom resources": ["Eigene Ressourcen", "Özel kaynaklar"], "Other": ["Sonstiges", "Diğer"],
  "All namespaces": ["Alle Namespaces", "Tüm ad alanları"], "Namespace": ["Namespace", "Ad alanı"], "Name": ["Name", "Ad"], "Kind of resource": ["Art der Ressource", "Kaynak türü"], "Filter": ["Filtern", "Filtrele"],
  "Apply YAML…": ["YAML anwenden…", "YAML uygula…"], "Apply YAML": ["YAML anwenden", "YAML uygula"], "Review and apply…": ["Prüfen und anwenden…", "Gözden geçir ve uygula…"], "Review and save…": ["Prüfen und speichern…", "Gözden geçir ve kaydet…"], "Discard changes": ["Änderungen verwerfen", "Değişiklikleri at"], "Clear": ["Leeren", "Temizle"], "Close": ["Schließen", "Kapat"],
  "Paste one or more resources. Paw shows what would change before anything does.": ["Füge eine oder mehrere Ressourcen ein. Paw zeigt, was sich ändern würde, bevor etwas passiert.", "Bir veya daha çok kaynak yapıştır. Bir şey olmadan önce Paw neyin değişeceğini gösterir."],
  "Resources that name no namespace go to {ns}.": ["Ressourcen ohne Namespace kommen nach {ns}.", "Ad alanı belirtmeyen kaynaklar {ns} alanına gider."], "kubectl's default namespace": ["kubectls Standard-Namespace", "kubectl'in varsayılan ad alanı"],
  "Paw shows the difference before it saves.": ["Paw zeigt vor dem Speichern den Unterschied.", "Paw kaydetmeden önce farkı gösterir."], "Edited, not saved.": ["Bearbeitet, nicht gespeichert.", "Düzenlendi, kaydedilmedi."],
  "A Secret's values are hidden, so it can't be edited here. Apply YAML can replace it.": ["Die Werte eines Secrets sind verborgen, deshalb lässt es sich hier nicht bearbeiten. „YAML anwenden“ kann es ersetzen.", "Bir Secret'ın değerleri gizlidir, bu yüzden burada düzenlenemez. “YAML uygula” ile değiştirilebilir."],
  "Description": ["Beschreibung", "Açıklama"], "Logs": ["Logs", "Günlükler"], "Pods": ["Pods", "Pod'lar"], "Delete…": ["Löschen…", "Sil…"], "Delete {n}…": ["{n} löschen…", "{n} öğeyi sil…"], "Scale…": ["Skalieren…", "Ölçekle…"], "Restart…": ["Neu starten…", "Yeniden başlat…"], "Replicas": ["Replicas", "Kopyalar"], "Cancel": ["Abbrechen", "Vazgeç"],
  "Container": ["Container", "Kapsayıcı"], "Before its restart": ["Vor dem Neustart", "Yeniden başlamadan önce"], "Wrap lines": ["Zeilen umbrechen", "Satırları kaydır"], "It has written nothing.": ["Er hat nichts geschrieben.", "Hiçbir şey yazmamış."],
  "Nodes ready": ["Nodes bereit", "Hazır düğümler"], "Pods running": ["Pods laufen", "Çalışan pod'lar"], "Workloads ready": ["Workloads bereit", "Hazır iş yükleri"], "Warnings": ["Warnungen", "Uyarılar"],
  "Needs attention": ["Braucht Aufmerksamkeit", "İlgi gerekiyor"], "Everything runs as it should.": ["Alles läuft, wie es soll.", "Her şey olması gerektiği gibi çalışıyor."], "Latest warnings": ["Letzte Warnungen", "Son uyarılar"], "No warnings.": ["Keine Warnungen.", "Uyarı yok."],
  "State": ["Zustand", "Durum"], "Resource": ["Ressource", "Kaynak"], "Reason": ["Grund", "Neden"], "Message": ["Meldung", "İleti"], "Last seen": ["Zuletzt", "Son görülme"], "{ready} of {wanted} ready": ["{ready} von {wanted} bereit", "{wanted} içinden {ready} hazır"],
  "Nothing matches.": ["Nichts passt.", "Eşleşen yok."], "None here.": ["Hier gibt es keine.", "Burada yok."], "The first {n} of {total}.": ["Die ersten {n} von {total}.", "{total} içinden ilk {n}."], "Select": ["Auswählen", "Seç"], "Select all": ["Alle auswählen", "Tümünü seç"],
  "Reading the cluster…": ["Der Cluster wird gelesen…", "Küme okunuyor…"], "Can't read this": ["Das kann nicht gelesen werden", "Bu okunamıyor"], "Live": ["Live", "Canlı"], "Not everything can be read. {error}": ["Nicht alles kann gelesen werden. {error}", "Her şey okunamıyor. {error}"],
  "Nothing would change.": ["Es würde sich nichts ändern.", "Hiçbir şey değişmezdi."], "Done.": ["Erledigt.", "Tamam."],
  "The YAML isn't right here, or just above.": ["Hier oder direkt darüber stimmt das YAML nicht.", "YAML burada ya da hemen üstünde hatalı."], "YAML is indented with spaces, not tabs.": ["YAML wird mit Leerzeichen eingerückt, nicht mit Tabs.", "YAML sekmeyle değil, boşlukla girintilenir."], "This quote is never closed.": ["Dieses Anführungszeichen wird nie geschlossen.", "Bu tırnak hiç kapatılmıyor."], "This key is here twice.": ["Diesen Schlüssel gibt es hier zweimal.", "Bu anahtar burada iki kez var."], "A value with “: ” in it needs quotes, or a line of its own.": ["Ein Wert mit „: “ darin braucht Anführungszeichen oder eine eigene Zeile.", "İçinde “: ” olan bir değer tırnak ya da kendi satırını ister."],
};
// The editor's own words (CodeMirror's).
const EDITOR_WORDS = {
  "Find": ["Suchen", "Bul"], "Replace": ["Ersetzen", "Değiştir"], "next": ["weiter", "sonraki"], "previous": ["zurück", "önceki"], "all": ["alle", "tümü"], "match case": ["Groß/klein", "büyük/küçük harf"], "regexp": ["Regex", "düzenli ifade"], "by word": ["ganzes Wort", "tam kelime"], "replace": ["ersetzen", "değiştir"], "replace all": ["alle ersetzen", "tümünü değiştir"], "close": ["schließen", "kapat"], "Go to line": ["Gehe zu Zeile", "Satıra git"], "go": ["los", "git"], "Folded lines": ["Eingeklappte Zeilen", "Katlanmış satırlar"], "Unfolded lines": ["Ausgeklappte Zeilen", "Açılmış satırlar"], "to": ["bis", "ile"], "folded code": ["eingeklappter Code", "katlanmış kod"], "unfold": ["ausklappen", "aç"], "Fold line": ["Zeile einklappen", "Satırı katla"], "Unfold line": ["Zeile ausklappen", "Satırı aç"], "current match": ["aktueller Treffer", "geçerli eşleşme"], "on line": ["in Zeile", "satırda"], "replaced match on line $": ["Treffer in Zeile $ ersetzt", "$. satırdaki eşleşme değiştirildi"], "replaced $ matches": ["$ Treffer ersetzt", "$ eşleşme değiştirildi"], "Selection deleted": ["Auswahl gelöscht", "Seçim silindi"],
};
const t = (en, vars = {}) => (LANG === "en" ? en : WORDS[en]?.[LANG === "de" ? 0 : 1] ?? en).replace(/\{(\w+)\}/g, (m, k) => (k in vars ? vars[k] : m));

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

// ---------- the kinds ----------

const GROUPS = [
  ["Workloads", ["pods", "deployments.apps", "statefulsets.apps", "daemonsets.apps", "replicasets.apps", "jobs.batch", "cronjobs.batch"]],
  ["Network", ["services", "ingresses.networking.k8s.io", "endpointslices.discovery.k8s.io", "networkpolicies.networking.k8s.io"]],
  ["Configuration", ["configmaps", "secrets", "horizontalpodautoscalers.autoscaling", "poddisruptionbudgets.policy"]],
  ["Storage", ["persistentvolumeclaims", "persistentvolumes", "storageclasses.storage.k8s.io"]],
  ["Cluster", ["nodes", "namespaces", "events"]],
  ["Access", ["serviceaccounts", "roles.rbac.authorization.k8s.io", "rolebindings.rbac.authorization.k8s.io", "clusterroles.rbac.authorization.k8s.io", "clusterrolebindings.rbac.authorization.k8s.io"]],
];
/** Listed twice by the cluster (events), or only the cluster's own business. */
const SKIP = new Set(["events.events.k8s.io", "componentstatuses"]);
const HAS_LOGS = new Set(["pods", "deployments.apps", "statefulsets.apps", "daemonsets.apps", "replicasets.apps", "jobs.batch"]);
const HAS_PODS = new Set(["deployments.apps", "statefulsets.apps", "daemonsets.apps", "replicasets.apps", "jobs.batch", "services"]);
const RESTARTS = new Set(["deployments.apps", "statefulsets.apps", "daemonsets.apps"]);
const SCALES = new Set(["deployments.apps", "statefulsets.apps", "replicasets.apps"]);

let kinds = [];
const kindOf = (id) => kinds.find((k) => k.id === id);
/** NetworkPolicy, networkpolicies → NetworkPolicies. */
function plural(k) {
  if (!k) return "";
  const one = k.kind.toLowerCase();
  return k.name === one ? k.kind : k.name.startsWith(one) ? k.kind + k.name.slice(one.length) : k.name === `${one.slice(0, -1)}ies` ? `${k.kind.slice(0, -1)}ies` : k.kind;
}
/** An event's "pod/x" or an owner's "ReplicaSet" → a kind here. */
const findKind = (word) => { const w = String(word).toLowerCase(); return kinds.find((k) => k.kind.toLowerCase() === w && !SKIP.has(k.id)); };
function grouped() {
  const known = new Set(GROUPS.flatMap(([, l]) => l));
  const rest = kinds.filter((k) => !known.has(k.id) && !SKIP.has(k.id)).sort((a, b) => a.kind.localeCompare(b.kind));
  const own = (k) => k.group.includes(".") && !k.group.endsWith(".k8s.io");
  return [...GROUPS.map(([g, l]) => [g, l.map(kindOf).filter(Boolean)]), ["Custom resources", rest.filter(own)], ["Other", rest.filter((k) => !own(k))]].filter(([, l]) => l.length);
}

// ---------- what's shown ----------

let ctx = null, contexts = [], spaces = [];
// view: "overview", "list" (of kind), "one" (resource `one`, its `tab`), "apply".
let ui = { view: "overview", context: "", space: "", kind: "pods", one: null, tab: "describe" };
let find = "", sort = null, chosen = new Set(), scaling = false;
let log = { container: "", previous: false, wrap: true };
let draft = "";                 // Apply YAML's text
let yaml = null;                // the editor (yaml.js)
const edits = new Map();        // a resource's YAML being edited, by its key
let data = null;                // what the view shows: { list } | { over } | { one, text }
let failed = "", note = null, busy = false;
let shown = true, timer = 0, turn = 0;

const keyOf = (r) => [r.kind ?? ui.kind, r.namespace ?? "", r.name].join(" ");
const here = (more) => ({ context: ui.context, ...more });

/** Read what the view needs, draw it, and again a little later. */
async function load() {
  clearTimeout(timer);
  const mine = ++turn;
  try {
    if (!kinds.length) {
      const r = await paw.kube.kinds(here());
      if (mine !== turn) return;
      kinds = r.kinds;
      // From here on this cluster, also if kubectl's current one changes.
      ui.context = r.context;
      paw.kube.list(here({ kind: "namespaces" })).then((l) => { spaces = l.rows.map((x) => x.name); draw(); }, () => {});
    }
    const got = await (ui.view === "overview" ? readOverview() : ui.view === "list" ? readList() : ui.view === "one" ? readOne() : null);
    if (mine !== turn) return;
    data = got;
    failed = "";
  } catch (e) {
    if (mine !== turn) return;
    failed = String(e?.message ?? e);
  }
  draw();
  if (shown && ui.view !== "apply" && !(ui.view === "one" && ui.tab === "yaml")) timer = setTimeout(load, ui.view === "one" && ui.tab === "logs" ? LOGS_EVERY : EVERY);
}

const readList = async () => ({ list: await paw.kube.list(here({ kind: ui.kind, namespace: kindOf(ui.kind)?.namespaced === false ? "" : ui.space })) });

async function readOne() {
  const o = ui.one, same = data?.one && keyOf(data.one.asked) === keyOf(o);
  // Its YAML changes all the time (status): read again only when opened.
  const one = same && ui.tab !== "yaml" ? data.one : { ...await paw.kube.object(here(o)), asked: o };
  if (ui.tab === "yaml") return { one };
  if (ui.tab === "logs") {
    if (!one.containers.includes(log.container)) log.container = one.containers[0] ?? "";
    return { one, text: (await paw.kube.logs(here({ ...o, container: log.container, previous: log.previous, lines: 1000 }))).text };
  }
  if (ui.tab === "pods") return { one, list: await paw.kube.list(here({ kind: "pods", namespace: o.namespace, selector: one.selector })) };
  return { one, text: (await paw.kube.describe(here(o))).text };
}

async function readOverview() {
  const ask = (kind, namespace = ui.space) => paw.kube.list(here({ kind, namespace })).then((r) => ({ kind, ...r }), (e) => ({ kind, rows: [], columns: [], error: String(e?.message ?? e) }));
  const [nodes, pods, events, ...work] = await Promise.all([ask("nodes", ""), ask("pods"), ask("events"), ask("deployments.apps"), ask("statefulsets.apps"), ask("daemonsets.apps")]);
  if (nodes.error && pods.error) throw new Error(pods.error);
  return { over: { nodes, pods, events, work } };
}

// ---------- states ----------

const cell = (l, r, column) => r.cells[l.columns.indexOf(column)] ?? "";
/** What a state means: good, rest, move or bad. */
function look(s) {
  if (/^(Running|Ready|Active|Bound|Available|True|Normal|Established|Healthy|Synced)$/i.test(s)) return "good";
  if (/^(Completed|Complete|Succeeded|Released|False)$/i.test(s)) return "rest";
  if (/err|backoff|fail|crash|evicted|oomkilled|lost|notready|unknown|invalid|deadline|warning/i.test(s)) return "bad";
  return "move";
}
const state = (s, how = look(s)) => `<span class="st"><span class="dot ${how}"></span>${esc(s)}</span>`;
/** [ready, wanted] of a workload's row, or null. */
function readiness(l, r) {
  const m = cell(l, r, "READY").match(/^(\d+)\/(\d+)$/);
  if (m) return [+m[1], +m[2]];
  const wanted = cell(l, r, "DESIRED"), ready = cell(l, r, "READY");
  return /^\d+$/.test(wanted) && /^\d+$/.test(ready) ? [+ready, +wanted] : null;
}

// ---------- drawing ----------

const open = (kind, r, text = r.name) => `<button class="link" data-open="${esc(JSON.stringify({ kind, namespace: r.namespace || "", name: r.name }))}">${esc(text)}</button>`;
const title = (c) => (/^(IP|CPU|URL|UID|TLS)$/.test(c) ? c : c.slice(0, 1) + c.slice(1).toLowerCase().replace(/\bip\b/g, "IP"));
/** Columns that say nothing here, or only what the YAML is for. */
const DULL = new Set(["SELECTOR", "NOMINATED NODE", "READINESS GATES", "SUBOBJECT", "SOURCE", "FIRST SEEN"]);

/** "5d3h", "2 (14h ago)", "3/4", "512Mi" → a number to sort by; else its text. */
function rank(s) {
  if (/^(\d+[ydhms])+$/.test(s)) return [...s.matchAll(/(\d+)([ydhms])/g)].reduce((n, [, d, u]) => n + d * { y: 31536000, d: 86400, h: 3600, m: 60, s: 1 }[u], 0);
  return /^\d+(\.\d+)?\b/.test(s) ? parseFloat(s) : null;
}
function sorted(rows, value) {
  return rows.map((r) => [r, value(r)]).sort(([, a], [, b]) => {
    const x = rank(a), y = rank(b);
    return (x != null && y != null ? x - y : a.localeCompare(b, undefined, { numeric: true })) * sort.dir;
  }).map(([r]) => r);
}

function listHtml(l, kind, pick) {
  const k = kindOf(kind), f = find.trim().toLowerCase();
  const inAll = k?.namespaced !== false && !ui.space && ui.view === "list";
  let rows = l.rows.filter((r) => !f || [r.name, r.namespace, ...r.cells].some((c) => c.toLowerCase().includes(f)));
  if (!rows.length) return `<div class="empty">${esc(t(l.rows.length ? "Nothing matches." : "None here."))}</div>`;
  const cols = l.columns.map((c, i) => [c, i]).filter(([c, i]) => !DULL.has(c) && l.rows.some((r) => r.cells[i] && r.cells[i] !== "<none>"));
  if (sort && sort.kind === kind) {
    const i = l.columns.indexOf(sort.by);
    rows = sorted(rows, (r) => (sort.by === "NAME" ? r.name : sort.by === "NAMESPACE" ? r.namespace : r.cells[i] ?? ""));
  } else if (kind === "events") rows = rows.slice().reverse();
  const head = (c, text) => { const on = sort?.kind === kind && sort.by === c; return `<th${on ? ` aria-sort="${sort.dir > 0 ? "ascending" : "descending"}"` : ""}><button data-sort="${esc(c)}">${esc(text)}${on ? (sort.dir > 0 ? " ↑" : " ↓") : ""}</button></th>`; };
  const show = (r, c, i) => {
    const v = r.cells[i];
    if (!v || v === "<none>") return `<td class="dim">–</td>`;
    if (["STATUS", "PHASE", "STATE"].includes(c) || (c === "TYPE" && kind === "events")) return `<td>${state(v)}</td>`;
    if (c === "READY" && readiness(l, r)) { const [a, b] = readiness(l, r); return `<td>${a < b && !/^Completed$/.test(cell(l, r, "STATUS")) ? state(v, "move") : esc(v)}</td>`; }
    if (c === "OBJECT" && v.includes("/")) { const [w, n] = v.split("/"); const to = findKind(w); return `<td>${to ? open(to.id, { namespace: r.namespace, name: n }, v) : esc(v)}</td>`; }
    return c === "MESSAGE" ? `<td class="wrap">${esc(v)}</td>` : `<td title="${esc(v)}">${esc(v)}</td>`;
  };
  const all = pick && rows.every((r) => chosen.has(keyOf(r)));
  return `<div class="scroll"><table><thead><tr>${pick ? `<th class="c"><input type="checkbox" data-all aria-label="${esc(t("Select all"))}"${all ? " checked" : ""}></th>` : ""}${inAll ? head("NAMESPACE", t("Namespace")) : ""}${head("NAME", t("Name"))}${cols.map(([c]) => head(c, title(c))).join("")}</tr></thead><tbody>${rows.map((r) => {
    const key = keyOf({ ...r, kind });
    return `<tr${pick && chosen.has(key) ? ` class="on"` : ""}>${pick ? `<td class="c"><input type="checkbox" data-pick="${esc(key)}" aria-label="${esc(`${t("Select")} ${r.name}`)}"${chosen.has(key) ? " checked" : ""}></td>` : ""}${inAll ? `<td class="dim">${esc(r.namespace)}</td>` : ""}<td title="${esc(r.name)}">${open(kind, r)}</td>${cols.map(([c, i]) => show(r, c, i)).join("")}</tr>`;
  }).join("")}</tbody></table></div>${l.total > l.rows.length ? `<div class="empty">${esc(t("The first {n} of {total}.", { n: l.rows.length, total: l.total }))}</div>` : ""}`;
}

function overviewHtml({ nodes, pods, events, work }) {
  const isUp = (r) => /^Ready\b/.test(cell(nodes, r, "STATUS"));
  const status = (r) => cell(pods, r, "STATUS"), over = (r) => look(status(r)) === "rest";
  const fine = (r) => { const n = readiness(pods, r); return status(r) === "Running" && (!n || n[0] >= n[1]); };
  const live = pods.rows.filter((r) => !over(r));
  const loads = work.flatMap((l) => l.rows.map((r) => ({ l, r, n: readiness(l, r) })));
  const warn = events.rows.filter((r) => cell(events, r, "TYPE") !== "Normal").reverse();
  const tile = (kind, label, n, of) => `<button class="tile" data-kind="${kind}"><div class="l">${esc(t(label))}</div><div class="n">${n}${of == null ? "" : ` <small>/ ${of}</small>`}</div></button>`;
  const bad = [
    ...nodes.rows.filter((r) => !isUp(r) || cell(nodes, r, "STATUS").includes(",")).map((r) => ["nodes", r, state(cell(nodes, r, "STATUS"), isUp(r) ? "move" : "bad"), ""]),
    ...loads.filter(({ n }) => n && n[0] < n[1]).map(({ l, r, n }) => [l.kind, r, state(t("{ready} of {wanted} ready", { ready: n[0], wanted: n[1] }), n[0] ? "move" : "bad"), ""]),
    ...live.filter((r) => !fine(r)).map((r) => ["pods", r, state(status(r) === "Running" ? cell(pods, r, "READY") : status(r), status(r) === "Running" ? "move" : look(status(r))), cell(pods, r, "AGE")]),
  ];
  const errors = [nodes, pods, events, ...work].filter((l) => l.error);
  return `<div class="tiles">
    ${nodes.error ? "" : tile("nodes", "Nodes ready", nodes.rows.filter(isUp).length, nodes.rows.length)}
    ${tile("pods", "Pods running", live.filter(fine).length, live.length)}
    ${tile("deployments.apps", "Workloads ready", loads.filter(({ n }) => n && n[0] >= n[1]).length, loads.length)}
    ${tile("events", "Warnings", warn.length)}
  </div>${errors.length ? `<div class="empty">${esc(t("Not everything can be read. {error}", { error: errors[0].error }))}</div>` : ""}
  <h2>${esc(t("Needs attention"))}</h2>
  ${bad.length ? `<div class="scroll"><table><thead><tr>${["State", "Resource", "Namespace"].map((h) => `<th>${esc(t(h))}</th>`).join("")}</tr></thead><tbody>${bad.slice(0, 100).map(([k, r, s]) => `<tr><td>${s}</td><td><span class="dim">${esc(kindOf(k)?.kind ?? k)}</span> ${open(k, r)}</td><td class="dim">${esc(r.namespace || "–")}</td></tr>`).join("")}</tbody></table></div>` : `<div class="empty">${esc(t("Everything runs as it should."))}</div>`}
  <h2>${esc(t("Latest warnings"))}</h2>
  ${warn.length ? `<div class="scroll"><table><thead><tr>${["Last seen", "Reason", "Resource", "Message"].map((h) => `<th>${esc(t(h))}</th>`).join("")}</tr></thead><tbody>${warn.slice(0, 20).map((r) => {
    const what = cell(events, r, "OBJECT"), [w, n] = what.split("/"), to = findKind(w);
    return `<tr><td class="dim">${esc(cell(events, r, "LAST SEEN"))}</td><td>${esc(cell(events, r, "REASON"))}</td><td>${to ? open(to.id, { namespace: r.namespace, name: n }, what) : esc(what)}</td><td class="wrap">${esc(cell(events, r, "MESSAGE"))}</td></tr>`;
  }).join("")}</tbody></table></div>` : `<div class="empty">${esc(t("No warnings."))}</div>`}`;
}

/** Put html in el if it's another; what has the keyboard keeps it. */
const was = new WeakMap();
function put(el, html) {
  if (was.get(el) === html) return;
  was.set(el, html);
  const f = document.activeElement, inside = el.contains(f), key = inside ? Object.entries(f.dataset)[0] : null;
  const typed = inside && f.matches("input[type=search], input[type=number]") ? [f.value, f.type === "search" ? f.selectionStart : null] : null;
  el.innerHTML = html;
  if (!key) return;
  const again = [...el.querySelectorAll(`[data-${key[0].replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}]`)].find((b) => b.dataset[key[0]] === key[1]);
  if (!again) return;
  if (typed) again.value = typed[0];
  again.focus({ preventScroll: true });
  if (typed?.[1] != null) again.setSelectionRange(typed[1], typed[1]);
}
const options = (l, now) => l.map(([v, text]) => `<option value="${esc(v)}"${v === now ? " selected" : ""}>${esc(text)}</option>`).join("");
const btn = (act, text, cls = "", off = false) => `<button class="btn ${cls}" data-act="${act}"${off || busy ? " disabled" : ""}>${esc(text)}</button>`;

function tabsOf(kind, one) {
  return [["describe", "Description"], ["yaml", "YAML"], ...(HAS_LOGS.has(kind) ? [["logs", "Logs"]] : []), ...(HAS_PODS.has(kind) && one?.selector ? [["pods", "Pods"]] : [])];
}

function barHtml() {
  if (ui.view === "list") {
    const k = kindOf(ui.kind), n = chosen.size;
    return `<h1>${esc(plural(k) || ui.kind)}</h1>${data?.list ? `<span class="dim">${data.list.total}</span>` : ""}<span class="grow"></span>
      <input type="search" data-find value="${esc(find)}" placeholder="${esc(t("Filter"))}" aria-label="${esc(t("Filter"))}" spellcheck="false" autocapitalize="off" autocorrect="off">
      ${k?.verbs.includes("delete") ? btn("delete-chosen", n ? t("Delete {n}…", { n }) : t("Delete…"), "bad", !n) : ""}`;
  }
  if (ui.view === "apply") return `<h1>${esc(t("Apply YAML"))}</h1>`;
  if (ui.view !== "one") return "";
  const o = ui.one, k = kindOf(o.kind), one = data?.one, can = (v) => k?.verbs.includes(v);
  return `<button class="link" data-act="back">‹ ${esc(plural(k))}</button><h1>${esc(o.name)}</h1><span class="dim">${esc(o.namespace)}</span><span class="grow"></span>
    ${scaling ? `<label>${esc(t("Replicas"))} <input type="number" min="0" data-replicas value="${esc(one?.replicas ?? 1)}"></label>${btn("scale-to", t("Scale…"), "main")}${btn("scale-no", t("Cancel"))}`
      : `${SCALES.has(o.kind) && can("patch") ? btn("scale", t("Scale…")) : ""}${RESTARTS.has(o.kind) && can("patch") ? btn("restart", t("Restart…")) : ""}${can("delete") ? btn("delete", t("Delete…"), "bad") : ""}`}
    <div class="tabs" role="tablist">${tabsOf(o.kind, one).map(([id, text]) => `<button role="tab" data-tab="${id}" aria-selected="${id === ui.tab}">${esc(t(text))}</button>`).join("")}</div>
    ${ui.tab === "logs" ? `${one?.containers.length > 1 ? `<select data-container aria-label="${esc(t("Container"))}">${options(one.containers.map((c) => [c, c]), log.container)}</select>` : ""}
      <label><input type="checkbox" data-previous${log.previous ? " checked" : ""}> ${esc(t("Before its restart"))}</label><label><input type="checkbox" data-wrap${log.wrap ? " checked" : ""}> ${esc(t("Wrap lines"))}</label>` : ""}`;
}

function mainHtml() {
  if (failed && !data) return `<div class="big"><b>${esc(t("Can't read this"))}</b>${esc(failed)}</div>`;
  if (!data) return `<div class="big">${esc(t("Reading the cluster…"))}</div>`;
  if (data.over) return overviewHtml(data.over);
  if (data.list) return listHtml(data.list, ui.view === "one" ? "pods" : ui.kind, ui.view === "list" && kindOf(ui.kind)?.verbs.includes("delete"));
  return data.text ? `<pre${ui.tab === "logs" && log.wrap ? ` class="wrap"` : ""}>${esc(data.text)}</pre>` : `<div class="empty">${esc(t("It has written nothing."))}</div>`;
}

const editing = () => ui.view === "apply" || (ui.view === "one" && ui.tab === "yaml" && !!data?.one);
/** The text in the editor and what it was. */
const text = () => (ui.view === "apply" ? [draft, ""] : [edits.get(keyOf(ui.one)) ?? data.one.yaml, data.one.yaml]);

function draw(now = false) {
  if (!ctx) return;
  put($("context"), options([...new Set([ui.context, ...contexts].filter(Boolean))].map((c) => [c, c]), ui.context));
  $("context").hidden = !ui.context && !contexts.length;
  $("space").hidden = !spaces.length;
  put($("space"), options([["", t("All namespaces")], ...[...new Set([...spaces, ui.space].filter(Boolean))].map((s) => [s, s])], ui.space));
  const at = ui.view === "overview" ? "" : ui.view === "apply" ? null : ui.view === "one" ? ui.one.kind : ui.kind, g = grouped();
  put($("side"), `<button data-kind="" aria-current="${at === ""}">${esc(t("Overview"))}</button>${g.map(([name, l]) => `<h3>${esc(t(name))}</h3>${l.map((k) => `<button data-kind="${esc(k.id)}" aria-current="${k.id === at}" title="${esc(k.id)}">${esc(plural(k))}</button>`).join("")}`).join("")}`);
  put($("pick"), `<option value="">${esc(t("Overview"))}</option>${g.map(([name, l]) => `<optgroup label="${esc(t(name))}">${options(l.map((k) => [k.id, plural(k)]), at)}</optgroup>`).join("")}`);
  if (at != null) $("pick").value = at;
  put($("live"), !data || ui.view === "apply" ? "" : failed ? "" : state(t("Live"), "good"));
  const say = note ?? (failed && data ? { bad: true, text: failed } : null);
  $("note").hidden = !say;
  $("note").classList.toggle("bad", !!say?.bad);
  put($("note"), say ? `<span class="t">${esc(say.text)}</span>${note ? `<button class="link" data-act="note">${esc(t("Close"))}</button>` : ""}` : "");
  put($("bar"), barHtml());
  const hidden = $("edit").hidden;
  $("main").hidden = editing();
  $("edit").hidden = !editing();
  if (editing()) { drawEditor(); if (hidden) yaml.shown(); }
  else {
    // Not under text you're selecting; a log stays at its end if you're there.
    const m = $("main"), sel = getSelection();
    if (now || !sel || sel.isCollapsed || !m.contains(sel.anchorNode)) {
      const end = ui.view === "one" && ui.tab === "logs" && m.scrollHeight - m.scrollTop - m.clientHeight < 30;
      put(m, mainHtml());
      if (end) m.scrollTop = m.scrollHeight;
    }
  }
  ctx.setStatus(ui.context ? `${ui.context}${ui.space ? ` · ${ui.space}` : ""}` : "");
  ctx.setUnsaved(!!draft.trim() || edits.size > 0);
}

function drawEditor() {
  const [now, before] = text(), a = ui.view === "apply", readOnly = !a && (data.one.hidden || !kindOf(ui.one.kind)?.verbs.includes("update"));
  yaml.show(a ? "" : `${ui.context} ${keyOf(ui.one)}`, now, { readOnly, placeholder: a ? "apiVersion: apps/v1\nkind: Deployment\n…" : "" });
  put($("acts"), a
    ? `<span class="dim">${esc(t("Paste one or more resources. Paw shows what would change before anything does."))} ${esc(t("Resources that name no namespace go to {ns}.", { ns: ui.space || t("kubectl's default namespace") }))}</span>${btn("clear", t("Clear"), "", !now)}${btn("apply", t("Review and apply…"), "main", !now.trim())}`
    : data.one.hidden ? `<span class="dim">${esc(t("A Secret's values are hidden, so it can't be edited here. Apply YAML can replace it."))}</span>`
      : readOnly ? "" : `<span class="dim">${esc(t(now === before ? "Paw shows the difference before it saves." : "Edited, not saved."))}</span>${btn("discard", t("Discard changes"), "", now === before)}${btn("save", t("Review and save…"), "main", now === before)}`);
}

function go(more) {
  const kind = more.kind ?? ui.kind;
  if (kind !== ui.kind || more.view !== ui.view) { find = ""; chosen = new Set(); }
  ui = { ...ui, ...more };
  scaling = false;
  // Another resource (or tab) shows nothing old.
  data = ui.view === "one" && data?.one && keyOf(data.one.asked) === keyOf(ui.one) && ui.tab !== "yaml" ? { one: data.one, text: "…" } : null;
  failed = "";
  note = null;
  keep();
  draw(true);
  $("main").scrollTop = 0;
  load();
}
/** What's kept with the tab, on disk: not a Secret someone pasted. */
const keep = () => ctx.setState({ ...ui, draft: draft.length < 40000 && !/kind["']?\s*:\s*["']?Secret/.test(draft) ? draft : "" });

// ---------- changes: Paw asks first ----------

async function change(op, o, then) {
  if (busy) return;
  busy = true;
  note = null;
  draw(true);
  try {
    const r = await paw.kube[op](here(o));
    if (r.same) note = { text: t("Nothing would change.") };
    if (r.done) { note = { text: r.said || t("Done.") }; then?.(); }
  } catch (e) {
    note = { bad: true, text: String(e?.message ?? e) };
  }
  busy = false;
  draw(true);
  if (ui.view !== "one" || ui.tab !== "yaml") load();
}

/** The cluster refuses an edit of an older version. Its status alone makes new
 *  ones all the time: when only that moved on (same generation), the edit goes
 *  on the newest; else the cluster says that someone changed it. */
async function onNewest(o, yaml) {
  const field = (s, k) => s.match(new RegExp(`^  ${k}: .*$`, "m"))?.[0];
  try {
    const now = (await paw.kube.object(here(o))).yaml, was = data.one.yaml, gen = field(was, "generation");
    const [a, b] = [field(was, "resourceVersion"), field(now, "resourceVersion")];
    if (gen && gen === field(now, "generation") && a && b) return yaml.replace(a, b);
  } catch { /* saving says what's wrong */ }
  return yaml;
}

const ACTS = {
  back: () => go({ view: "list", kind: ui.one.kind }),
  note: () => { note = null; draw(); },
  "delete-chosen": () => {
    const items = [...chosen].map((k) => { const [kind, namespace, name] = k.split(" "); return { kind, namespace, name }; });
    change("remove", { items }, () => { chosen = new Set(); });
  },
  delete: () => { const o = ui.one; change("remove", { items: [o] }, () => { edits.delete(keyOf(o)); const said = note; go({ view: "list", kind: o.kind }); note = said; }); },
  restart: () => change("restart", ui.one),
  scale: () => { scaling = true; draw(true); $("bar").querySelector("[data-replicas]")?.select(); },
  "scale-no": () => { scaling = false; draw(true); },
  "scale-to": () => {
    const v = $("bar").querySelector("[data-replicas]").value;
    change("scale", { ...ui.one, replicas: v === "" ? null : Number(v) }, () => { scaling = false; data = null; });
  },
  clear: () => { draft = ""; keep(); draw(true); yaml.focus(); },
  apply: () => change("apply", { yaml: draft, namespace: ui.space }, () => { draft = ""; keep(); }),
  discard: () => { edits.delete(keyOf(ui.one)); go({}); },
  save: async () => {
    const o = ui.one, yaml = await onNewest(o, edits.get(keyOf(o)));
    change("replace", { yaml, namespace: o.namespace }, () => { edits.delete(keyOf(o)); data = null; setTimeout(load, 0); });
  },
};

// ---------- for Paw Agent ----------

const full = (word) => { const w = String(word ?? "").toLowerCase(); return (kinds.find((k) => k.id === w) ?? kinds.find((k) => !SKIP.has(k.id) && (k.name === w || k.kind.toLowerCase() === w || k.short.split(",").includes(w))))?.id ?? w; };

async function toolList({ kind, namespace, find: f } = {}) {
  const l = await paw.kube.list(here({ kind: full(kind), namespace: namespace || "" })), w = String(f ?? "").toLowerCase();
  const rows = l.rows.filter((r) => !w || [r.name, r.namespace, ...r.cells].some((c) => c.toLowerCase().includes(w)));
  const cols = l.columns.map((c, i) => [c, i]).filter(([c]) => !DULL.has(c));
  const last = l.columns.includes("LAST SEEN") ? rows.slice(-150).reverse() : rows.slice(0, 150);
  return { context: l.context, total: rows.length, shown: last.length, rows: last.map((r) => ({ name: r.name, namespace: r.namespace || undefined, ...Object.fromEntries(cols.map(([c, i]) => [c.toLowerCase().replace(/\W+/g, "_"), r.cells[i]]).filter(([, v]) => v && v !== "<none>")) })) };
}
async function toolRead({ kind, name, namespace, what = "describe", container, previous, lines } = {}) {
  const o = here({ kind: full(kind), name, namespace: namespace || "" });
  const s = what === "yaml" ? (await paw.kube.object(o)).yaml : what === "logs" ? (await paw.kube.logs({ ...o, container, previous, lines: lines || 200 })).text : (await paw.kube.describe(o)).text;
  // A log's end counts, a description's start.
  return s.length <= 50000 ? s || "(nothing)" : what === "logs" ? `…\n${s.slice(-50000)}` : `${s.slice(0, 50000)}\n…`;
}
function toolPropose({ yaml } = {}) {
  const s = String(yaml ?? "").trim();
  if (!s) throw new Error("No YAML.");
  if (draft.trim() && draft.trim() !== s && draft !== proposed) throw new Error("The user has YAML of their own in the tab. Ask them to apply or clear it first.");
  proposed = draft = `${s}\n`;
  go({ view: "apply" });
  return `It's in the Kubernetes tab under “Apply YAML”, for the cluster ${ui.context}. Nothing has changed: the user reads it and decides.`;
}
let proposed = null;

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

paw.tab("kubernetes", {}, (c) => {
  ctx = c;
  document.documentElement.lang = LANG;
  colors(ctx.theme);
  const s = ctx.state ?? {}, one = s.one?.kind && s.one?.name ? { kind: String(s.one.kind), namespace: String(s.one.namespace ?? ""), name: String(s.one.name) } : null;
  ui = { view: ["overview", "list", "apply"].includes(s.view) || (s.view === "one" && one) ? s.view : "overview", context: String(s.context ?? ""), space: String(s.space ?? ""), kind: String(s.kind || "pods"), one, tab: ["describe", "yaml", "logs", "pods"].includes(s.tab) ? s.tab : "describe" };
  draft = String(s.draft ?? "");
  $("context").setAttribute("aria-label", t("Cluster"));
  $("space").setAttribute("aria-label", t("Namespace"));
  $("pick").setAttribute("aria-label", t("Kind of resource"));
  $("new").textContent = t("Apply YAML…");
  $("new").addEventListener("click", () => go({ view: "apply" }));
  yaml = yamlEditor($("yaml"), {
    words: Object.fromEntries(Object.entries(EDITOR_WORDS).map(([k, v]) => [k, LANG === "en" ? k : v[LANG === "de" ? 0 : 1]])),
    what: { syntax: t("The YAML isn't right here, or just above."), tab: t("YAML is indented with spaces, not tabs."), quote: t("This quote is never closed."), twice: t("This key is here twice."), colon: t("A value with “: ” in it needs quotes, or a line of its own.") },
    onChange: (v) => {
      if (!editing()) return;
      if (ui.view === "apply") { draft = v; keep(); } else if (v === data.one.yaml) edits.delete(keyOf(ui.one)); else edits.set(keyOf(ui.one), v);
      draw();
    },
    // ⌘S: what the main button does, if it can.
    onSave: () => $("acts").querySelector(".btn.main:not(:disabled)")?.click(),
  });
  const toKind = (k) => (k ? go({ view: "list", kind: k }) : go({ view: "overview" }));
  document.addEventListener("click", (e) => {
    const b = e.target.closest("[data-kind], [data-open], [data-act], [data-tab], [data-sort]");
    if (!b || b.disabled) return;
    const d = b.dataset;
    if (d.kind != null) toKind(d.kind);
    else if (d.open) { log = { ...log, container: "", previous: false }; go({ view: "one", one: JSON.parse(d.open), tab: "describe" }); }
    else if (d.act) ACTS[d.act]();
    else if (d.tab) go({ tab: d.tab });
    else {
      const kind = ui.view === "one" ? "pods" : ui.kind;
      sort = sort?.kind === kind && sort.by === d.sort ? (sort.dir > 0 ? { ...sort, dir: -1 } : null) : { kind, by: d.sort, dir: 1 };
      draw(true);
    }
  });
  document.addEventListener("input", (e) => {
    if (e.target.dataset.find != null) { find = e.target.value; draw(true); }
  });
  document.addEventListener("change", (e) => {
    const d = e.target.dataset, on = e.target.checked;
    if (e.target.id === "pick") toKind(e.target.value);
    else if (e.target.id === "space") { chosen = new Set(); ui.space = e.target.value; go(ui.view === "one" ? { view: "list", kind: ui.one.kind } : {}); }
    else if (e.target.id === "context") {
      kinds = []; spaces = []; edits.clear();
      go({ context: e.target.value, space: "", view: ui.view === "one" ? "list" : ui.view, kind: ui.view === "one" ? ui.one.kind : ui.kind });
    } else if (d.pick != null) { if (on) chosen.add(d.pick); else chosen.delete(d.pick); draw(true); }
    else if (d.all != null) { for (const b of document.querySelectorAll("[data-pick]")) if (on) chosen.add(b.dataset.pick); else chosen.delete(b.dataset.pick); draw(true); }
    else if (d.container != null) { log.container = e.target.value; go({}); }
    else if (d.previous != null) { log.previous = on; go({}); }
    else if (d.wrap != null) { log.wrap = on; draw(true); }
  });
  $("bar").addEventListener("keydown", (e) => {
    if (e.target.dataset.replicas == null) return;
    if (e.key === "Enter") ACTS["scale-to"]();
    if (e.key === "Escape") ACTS["scale-no"]();
  });
  ctx.on("visible", (on) => {
    if (on === shown) return;
    shown = on;
    if (on && !editing()) load(); else if (!on) clearTimeout(timer);
  });
  ctx.tool("list", toolList);
  ctx.tool("read", toolRead);
  ctx.tool("propose", toolPropose);
  paw.cluster.contexts().then((r) => { contexts = r.contexts; draw(); }, () => {});
  draw();
  load();
});
