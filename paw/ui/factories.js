// Factories: pipelines of agent nodes described in YAML files
// (~/.paw/factories/<id>.yaml), run by Paw's background process, so they keep
// going while the window is closed (src-tauri/src/factories/runner.rs).
//
// A factory tab looks like a task tab: the factory's graph on top (click a
// node for its task, settings and last run beside it), and below, Paw Agent,
// who can change the factory file for you. Run a task starts a run in the
// background; every change to a run comes back as a `factory:run` event.
//
// Loaded before app.js; everything here only runs when app.js calls it.

const factoryState = { dir: "", list: [], runs: new Map(), loaded: false, loading: null, triggers: { factories: {} }, cluster: null, harnesses: [], copies: new Map() };

// Factories that run on a Kubernetes cluster (src-tauri/src/cluster.rs) are in
// the same list, told apart by their id. Their file and folders aren't here.
const inCluster = (id) => String(id ?? "").startsWith("cluster:");
/** The factory's name without that. */
const plainId = (id) => String(id ?? "").replace(/^cluster:/, "");
// A factory runs on this computer (Local) or on Substrate (runs_on: substrate
// in its file). One of those with a file here is in the list once, with its
// file; what the cluster has of it is its copy (`deployed`: { id, same }).
const onSubstrate = (id) => { const f = factoryById(id); return inCluster(id) || !!f?.substrate || f?.factory?.runs_on === "substrate"; };
/** What its runs and its trigger go by: its copy in the cluster, once deployed. */
const runsAs = (id) => factoryById(id)?.deployed?.id ?? id;
/** The factory here a copy in the cluster is of, if there's one. */
const localOf = (id) => (inCluster(id) && factoryState.list.find((f) => f.deployed?.id === id)?.id) || id;

const RUN_STATE_TEXT = { running: tx("running"), done: tx("done"), failed: tx("failed"), stopped: tx("stopped") };

/** The factory files and their runs, from the background process. */
function loadFactories() {
  factoryState.loading ??= invoke("factory_list", { model: defaultPawModel() || null })
    .then((r) => {
      factoryState.dir = r.dir ?? "";
      const all = r.factories ?? [];
      const copies = new Set(all.map((f) => f.deployed?.id).filter(Boolean));
      factoryState.copies = new Map(all.filter((f) => copies.has(f.id)).map((f) => [f.id, f]));
      factoryState.list = all.filter((f) => !copies.has(f.id));
      factoryState.harnesses = r.harnesses ?? [];
      for (const S of sessions.values()) if (S.factory) S.factory.id = localOf(S.factory.id);
      if (r.triggers) factoryState.triggers = r.triggers;
      factoryState.cluster = r.cluster ?? null;
      // The cluster's runs go with it (disconnected, or another one).
      const here = new Set((r.runs ?? []).map((x) => x.id));
      for (const [id, x] of factoryState.runs) if (inCluster(x.factory) && !here.has(id)) factoryState.runs.delete(id);
      for (const run of r.runs ?? []) {
        // Lists come without the nodes' logs: keep the ones we have.
        const old = factoryState.runs.get(run.id);
        if (old) run.nodes.forEach((n, i) => { if (!n.log?.length && old.nodes[i]?.id === n.id) n.log = old.nodes[i].log; });
        factoryState.runs.set(run.id, run);
      }
      factoryState.loaded = true;
    })
    .catch((e) => { factoryState.error = String(e); })
    .finally(() => { factoryState.loading = null; renderFactoryTabs(); });
  return factoryState.loading;
}

/** A click on a factory's notification: its run, at the node that needs you. */
async function openNotified(t) {
  if (!t?.factory) return;
  if (!factoryState.loaded) await loadFactories();
  const F = await openFactory(t.factory);
  if (!F?.factory) return;
  if (t.run) F.factory.run = t.run;
  if (t.node) F.factory.selected = t.node;
  saveWorkspaceSoon();
  renderFactoryTabs();
}

function initFactories() {
  listen("notification:open", ({ payload }) => openNotified(payload));
  listen("factory:run", ({ payload }) => {
    const run = payload?.run;
    if (!run?.id) return;
    const before = factoryState.runs.get(run.id);
    factoryState.runs.set(run.id, run);
    renderFactoryTabs();
    // The node tabs of this run: a new question shows in the conversation too.
    for (const T of sessions.values()) {
      if (T.nodeOf?.run !== run.id) continue;
      const r = run.nodes.find((n) => n.id === T.nodeOf.node);
      const was = before?.nodes.find((n) => n.id === T.nodeOf.node);
      if (r?.question && r.question.request !== was?.question?.request) {
        sys(T, `? ${r.question.question}${r.question.choices?.length ? `  (${r.question.choices.join(" · ")})` : ""}`);
      }
      refresh(T);
    }
  });
  listen("factory:triggers", ({ payload }) => {
    if (!payload?.triggers) return;
    // Only the ones here: the cluster's stay.
    const theirs = Object.entries(factoryState.triggers.factories ?? {}).filter(([id]) => inCluster(id));
    factoryState.triggers = { ...payload.triggers, factories: { ...payload.triggers.factories, ...Object.fromEntries(theirs) } };
    renderFactoryTabs();
  });
  // Connected, disconnected, or other factories in the cluster. (A list that's
  // on its way may be from before that.)
  listen("factory:cluster", async () => { await factoryState.loading; loadFactories(); });
  // Countdowns to the next scheduled run.
  setInterval(() => { if (curS()?.factory && Object.keys(factoryState.triggers.factories ?? {}).length) renderFactoryTabs(); }, 15000);
  // Factory files change outside Paw too (an editor, an agent): look again.
  window.addEventListener("focus", () => loadFactories());
  // …or in a tab here (Edit file), where the window doesn't lose the focus.
  setInterval(() => lookAtEdited().catch(() => {}), 2000);
  $("factories-add")?.addEventListener("click", (e) => {
    e.stopPropagation();
    const r = e.currentTarget.getBoundingClientRect();
    contextMenu(r.left, r.bottom + 4, NEW_KINDS.map((k) => ({ label: NEW_TEXT[k], sub: NEW_SUB[k], run: () => askFactoryName(k) })), { stack: true });
  });
  $("factories-more")?.addEventListener("click", (e) => {
    e.stopPropagation();
    const r = e.currentTarget.getBoundingClientRect();
    factoriesMoreMenu(r.left, r.bottom + 4);
  });
  setInterval(() => { const S = curS(); if (S?.factory && onSubstrate(S.factory.id) && factoryState.cluster?.state === "connected") clusterDetails(shownRun(S)); }, CLUSTER_LOOK_MS);
  loadFactories();
}

// ---------- editing a factory's file ----------
/** The tab where a file is open in the terminal's editor (editInTerminal, beside). */
const terminalEditing = (path) => [...sessions.values()].find((T) => T.editing === path && T.shellBusy);

/** Edit file: in the plugin that edits text (the Editor), else in nvim (not
 *  installed: $VISUAL, $EDITOR or vi), in a pane on the right of the factory. */
async function editFactoryFile(S, f) {
  const P = paneOf(S);
  if (P && focusedPane !== P) focusPane(P, false);
  if (await openTextFile(S, f.path)) return;
  const open = terminalEditing(f.path);
  if (!open) return editInTerminal(S, f.path, { beside: true, editor: "nvim" });
  if (paneOf(open)) focusPane(paneOf(open));
  else await splitPane("row", () => select(open.sid));
}

/** Factory files open in a tab: saved since we read them? Then read them again.
 *  One more look after the tab closes (:wq saves and closes at once). */
let editedBefore = new Set();
async function lookAtEdited() {
  const files = [...factoryState.list, ...factoryState.harnesses];
  const now = new Set(files.map((f) => f.path).filter(Boolean)
    .filter((p) => terminalEditing(p) || [...sessions.values()].some((T) => T.plugin?.file === p)));
  const paths = new Set([...now, ...editedBefore]);
  editedBefore = now;
  for (const path of paths) {
    const at = await invoke("text_stat", { path }).catch(() => null);
    const f = files.find((x) => x.path === path);
    if (at && f && at.modified !== f.modified) return loadFactories();
  }
}

// ---------- the sidebar's Factories section ----------
const triggerOf = (id) => factoryState.triggers.factories?.[runsAs(id)] ?? null;
/** What a wait node waits for: { kind, text } (wait: "<command>", or wait: { command | approval | file | webhook | at }). */
function waitOf(node) {
  const w = node?.wait;
  if (w == null) return null;
  if (typeof w === "string") return { kind: "command", text: w };
  for (const kind of ["command", "approval", "file", "webhook", "at"]) {
    if (w[kind] != null) return { kind, text: kind === "webhook" ? "" : String(w[kind]) };
  }
  return { kind: "command", text: "" };
}
const TRIGGER_WORD = { watch: tx("Watching"), every: tx("Scheduled"), at: tx("Scheduled"), webhook: tx("Webhook"), file: tx("Watching files"), repeat: tx("Repeating") };

/** How a Substrate factory with a file here stands in the cluster ("" for others). */
function deployState(id) {
  const c = factoryState.cluster;
  if (inCluster(id) || !onSubstrate(id)) return "";
  const d = factoryById(id)?.deployed;
  return d ? (d.same ? "same" : "changed") : !c ? "offline" : c.state === "connected" ? "new" : "";
}
/** Why the operator can't run what the cluster has of it, if it can't. */
const clusterProblem = (id) => { const f = factoryById(id); return (f?.deployed ?? f)?.problem || ""; };
const DEPLOY_TEXT = { same: tx("deployed"), changed: tx("changed"), new: tx("not deployed"), offline: tx("no cluster") };

function factoryStatus(id) {
  const f = factoryById(id);
  const run = runsOf(id)[0];
  const t = triggerOf(id);
  const going = runsOf(id).filter((r) => r.state === "running");
  if (f?.error) return tx("Can't be read · fix the file");
  if (clusterProblem(id) && !going.length) return tx("The cluster can't run it");
  if (going.length > 1) return tx("{n} runs going", { n: going.length });
  if (going.length) return tx("Running · {progress}", { progress: runProgress(going[0]) });
  const trig = t ? (t.paused ? tx("Paused") : TRIGGER_WORD[t.kinds[0]] ?? tx("Armed")) : "";
  const where = deployState(id);
  const last = run ? tx("{state} {when}", { state: RUN_STATE_TEXT[run.state] ?? run.state, when: fmtWhen(run.started_at) }) : f && !["new", "offline"].includes(where) ? tx("never run") : "";
  return [DEPLOY_TEXT[where], trig, last].filter(Boolean).join(" · ");
}

/** "in 12m", "in 3h 5m". */
function fmtIn(ms) {
  const m = Math.max(0, Math.round((ms - Date.now()) / 60000));
  if (m < 1) return tx("in under a minute");
  if (m < 60) return tx("in {m}m", { m });
  return m % 60 ? tx("in {h}h {m}m", { h: Math.floor(m / 60), m: m % 60 }) : tx("in {h}h", { h: Math.floor(m / 60) });
}

/** The trigger part of a factory's summary: what starts it, and how it's doing. */
function repeatText(r) {
  if (!r) return "";
  const o = typeof r === "object" ? r : {};
  const goOn = o.on_failure === "continue";
  if (o.after) return goOn ? tx("Starts again {after} after a run finishes, even a failed one", { after: esc(o.after) })
    : tx("Starts again {after} after a run finishes; a failed run stops the loop", { after: esc(o.after) });
  return goOn ? tx("Starts again when a run finishes, even a failed one") : tx("Starts again when a run finishes; a failed run stops the loop");
}

/** Where programs in the cluster reach its webhooks and topics. */
const CLUSTER_HOOKS = "http://paw-operator.paw-system.svc";

function triggerHtml(id, def) {
  const t = def.trigger ?? {};
  const rep = def.repeat && def.repeat !== false ? repeatText(def.repeat) : "";
  if (!def.trigger && !rep) return `<label class="tk-lbl">${tx("Trigger")}</label><div class="tk-dim">${onSubstrate(id) ? tx("Manual: Run a task. Add a trigger to the file (every, at, webhook or topic) to start runs on their own, or repeat: true to loop.") : tx("Manual: Run a task. Add a trigger to the file (every, at, watch, webhook, file or topic) to start runs on their own, or repeat: true to loop.")}</div>`;
  const st = triggerOf(id);
  const rows = [];
  if (t.watch) rows.push(tx("When <code>{cmd}</code> starts succeeding (checked every {every})", { cmd: esc(t.watch), every: esc(t.every) }));
  else if (t.every) rows.push(tx("Every {every}", { every: esc(t.every) }));
  if (t.at) rows.push(tx("At {at}", { at: esc(t.at) }));
  if (t.file) rows.push(tx("When {file} changes", { file: esc(st?.watching_file ? tildify(st.watching_file) : t.file) }));
  if (t.webhook !== undefined && t.webhook !== false && t.webhook !== null) rows.push(tx("When its webhook is called"));
  if (t.topic) rows.push(t.match ? tx("For each event on <code>{topic}</code> matching <code>{match}</code>", { topic: esc(t.topic), match: esc(t.match) }) : tx("For each event on <code>{topic}</code>", { topic: esc(t.topic) }));
  if (rep) rows.push(rep);
  const parts = [`<label class="tk-lbl">${tx("Trigger")}${st?.paused ? ` <span class="fa-paused">${tx("paused")}</span>` : ""}</label><div>${rows.join("<br>")}</div>`];
  // How many runs it may have going at once (the file's parallel), and the ones waiting.
  const par = st?.parallel ?? def.parallel ?? 1;
  if (st?.waiting) {
    const queued = par === 1 ? tx("<b>{n} queued</b> · runs of this factory go one at a time", { n: st.waiting })
      : tx("<b>{n} queued</b> · runs of this factory go {par} at a time", { n: st.waiting, par });
    parts.push(`<div class="fa-waiting"><div>${queued}</div>
      ${onSubstrate(id) ? "" : `<button class="tk-btn primary" data-fact="par-up" title="${esc(tx("Let one more run go at the same time"))}">${tx("Allow {n} at once", { n: par + 1 })}</button>`}</div>`);
  }
  const edits = def.nodes.some((n) => !n.wait && n.edits !== false);
  const there = onSubstrate(id);
  if (there) { if (par > 1) parts.push(`<div class="tk-dim">${tx("Up to {n} runs at once", { n: par })}</div>`); }
  else parts.push(`<div class="fa-par"><span class="tk-dim">${tx("Runs at once")}</span>
    <button class="fa-zb" data-fact="par-down" title="${esc(tx("Fewer runs at the same time"))}"${par <= 1 ? " disabled" : ""}>−</button><b>${par}</b><button class="fa-zb" data-fact="par-up" title="${esc(tx("More runs at the same time"))}"${par >= 20 ? " disabled" : ""}>+</button></div>`);
  if (par > 1 && edits && !there) parts.push(`<div class="tk-dim">${tx("These runs share {folder} unless they're started in another folder: they take turns changing files there, but they'd also switch its git branch under each other.", { folder: esc(def.folder?.trim() || "~") })}</div>`);
  if (!st) {
    parts.push(`<div class="tk-dim">${there ? (["new", "offline"].includes(deployState(id)) ? tx("It counts once the factory is deployed.") : tx("The cluster hasn't picked this up yet.")) : tx("Paw's background process hasn't picked this up yet.")}</div>`);
    return parts.join("");
  }
  const bits = [];
  if (st.next && !st.paused && !t.watch) bits.push(tx("Next run {in} ({when})", { in: fmtIn(st.next), when: fmtWhen(st.next) }));
  if (st.last_check) bits.push(tx("Last check {when}: {result}", { when: fmtWhen(st.last_check.at), result: st.last_check.ok ? tx("succeeded") : tx("not yet") }));
  if (st.last_fired) bits.push(`${fmtWhen(st.last_fired)}: ${st.last_note}`);
  if (bits.length) parts.push(`<div class="tk-dim">${bits.map(esc).join("<br>")}</div>`);
  if (st.last_check?.output?.trim() && !st.last_check.ok) parts.push(`<details class="tk-fold"><summary>${tx("Check output")}</summary><div class="tk-pre">${esc(st.last_check.output.trim())}</div></details>`);
  if (t.topic) {
    const port = factoryState.triggers.port || 4747, topic = /^[a-z0-9._/-]+$/.test(t.topic) ? t.topic : "slack";
    parts.push(`<div class="fa-hook"><div class="tk-dim">${tx("Events come from plugins (paw.events.emit), from Paw (factory/<id> when a run ends), or a POST, for example")}</div><div class="tk-pre">curl -X POST -d '{"text":"hi"}' ${there ? CLUSTER_HOOKS + "/topics" : `http://127.0.0.1:${port}/events`}/${esc(topic.replace(/\/?\*$/, "") || "test")}</div></div>`);
  }
  if (st.webhook) {
    const token = st.webhook_secret ? ` -H "X-Paw-Token: <secret>"` : "";
    const hookNote = st.webhook_secret ? tx("The body goes to the nodes as the trigger's payload. The secret from the file has to come along (X-Paw-Token, or ?token=).")
      : there ? tx("The body goes to the nodes as the trigger's payload. Anything in the cluster can call it; give the webhook a secret to require one.")
      : tx("The body goes to the nodes as the trigger's payload. Anything on this Mac can call it; give the webhook a secret to require one.");
    parts.push(`<div class="fa-hook"><div class="tk-dim">${tx("POST to")}</div><div class="tk-pre">${esc(st.webhook)}</div><div class="tk-dim">${tx("for example")}</div><div class="tk-pre">curl -X POST${esc(token)} -d @alert.json ${esc(st.webhook)}</div><div class="tk-dim">${hookNote}</div></div>`);
    if (factoryState.triggers.server_error) parts.push(`<div class="tk-warn">${esc(factoryState.triggers.server_error)}</div>`);
  }
  return parts.join("");
}

// What + makes, each in its section.
const NEW_KINDS = ["local", "substrate", "harness"];
const NEW_TEXT = { local: tx("New Local Factory…"), substrate: tx("New Substrate Factory…"), harness: tx("New Harness…") };
const NEW_SUB = { local: tx("Runs on this computer, with what's installed here"), substrate: tx("Runs in a Kubernetes cluster, each node in a sandbox of its own"), harness: tx("The tools of Substrate factories: a Docker image") };

function renderFactoryNav() {
  const body = $("factories-body");
  if (!body) return;
  // You're naming a new one there.
  if (body.querySelector(".fa-naming")) return;
  const list = factoryState.list;
  const count = $("factories-count");
  if (count) count.textContent = list.length || "";
  if (!factoryState.loaded) { body.innerHTML = `<div class="sk-empty">…</div>`; return; }
  const open = new Set([...sessions.values()].filter((S) => S.factory && S.sid === activeId).map((S) => S.factory.id));
  // The filter, and pinned ones first.
  const q = navFilter("factories");
  const shown = list.filter((f) => navMatches(q, f.factory?.name, f.id, f.factory?.description, factoryStatus(f.id)));
  const harnesses = factoryState.harnesses.filter((h) => navMatches(q, h.harness?.name, h.id, h.harness?.description));
  if (!shown.length && !harnesses.length && q && list.length) { body.innerHTML = `<div class="sk-empty">${tx("No factories match.")}</div>`; return; }
  const pinned = shown.filter((f) => isPinned("factories", f.id));
  const rest = shown.filter((f) => !isPinned("factories", f.id));
  const row = (f) => {
    const run = runsOf(f.id)[0];
    const going = runsOf(f.id).filter((r) => r.state === "running");
    const dot = f.error || clusterProblem(f.id) ? "failed" : going.length ? "running" : run?.state === "failed" ? "failed" : "idle";
    const needs = going.reduce((n, r) => n + r.nodes.filter((x) => x.state === "needs").length, 0);
    return `<div class="nav-item${open.has(f.id) ? " active" : ""}" data-factory="${esc(f.id)}" title="${esc(f.factory?.description || tildify(f.path))}">
      <span class="dot ${dot}"></span>
      <span class="nav-text"><span class="nav-name">${esc(f.factory?.name || f.id)}</span><span class="nav-status">${esc(factoryStatus(f.id))}</span></span>
      ${needs ? `<span class="tab-badge">${needs}</span>` : ""}${pinButton("factories", f.id)}</div>`;
  };
  const head = (kind, title, more = "") => `<div class="nav-sub fa-sec-head">${`<span class="sk-sec-title">${title}</span>`}${more}<button class="sk-sec-add" data-fa-new="${kind}" title="${esc(NEW_TEXT[kind])}">+</button></div>`;
  const local = rest.filter((f) => !onSubstrate(f.id)), theirs = rest.filter((f) => onSubstrate(f.id));
  const none = (text) => (q ? "" : `<div class="sk-empty">${text}</div>`);
  const c = factoryState.cluster, lost = c?.state === "error";
  const where = c ? `<span class="fa-sec-where" title="${esc(lost ? tx("Can't reach it: {error}", { error: c.error || "?" }) : tx("The Kubernetes cluster {name}", { name: c.context }))}"><span class="dot ${lost ? "failed" : "idle"}"></span>${esc(c.context)}</span>` : "";
  const note = lost ? `<div class="sk-empty">${esc(tx("Can't reach it: {error}", { error: c.error || "?" }))}</div>`
    : c?.state === "connecting" ? `<div class="sk-empty">${tx("Connecting…")}</div>`
    : !c ? `<div class="sk-empty"><a href="#" data-fa-connect>${tx("Connect to a cluster…")}</a></div>` : "";
  body.innerHTML = (pinned.length ? `<div class="nav-pinned">${pinnedHead()}${pinned.map(row).join("")}</div>` : "")
    + `<div class="fa-sec" data-fa-sec="local">${head("local", tx("Local"))}${local.map(row).join("") || none(list.some((f) => !onSubstrate(f.id)) ? "" : tx("No factories yet. + makes one."))}</div>`
    + `<div class="fa-sec" data-fa-sec="substrate">${head("substrate", tx("Substrate"), where)}${note}${theirs.map(row).join("") || none(!c || lost || list.some((f) => onSubstrate(f.id)) ? "" : tx("No factories yet. + makes one."))}`
    + `<div class="fa-harnesses" data-fa-sec="harness">${head("harness", tx("Harnesses"))}${harnesses.map(harnessRow).join("")}</div></div>`;
}

// ---------- harnesses with a file of their own ----------
/** building, failed, ready, or how its file and the cluster's differ. */
function harnessStatus(h) {
  const d = h.deployed, st = d?.status ?? {};
  if (h.error) return { dot: "failed", text: tx("Can't be read · fix the file"), why: h.error };
  if (!d) return { dot: "idle", text: factoryState.cluster?.state === "connected" ? tx("not deployed") : "" };
  if (!d.same) return { dot: "idle", text: tx("changed") };
  if (st.state === "failed") return { dot: "failed", text: tx("couldn't be made ready"), why: st.message };
  if (st.state === "ready") return { dot: "idle", text: tx("ready"), why: st.image?.replace(/(@sha256:[0-9a-f]{12})[0-9a-f]+$/, "$1…") };
  return { dot: "running", text: tx("getting ready…") };
}

function harnessRow(h) {
  const s = harnessStatus(h);
  return `<div class="nav-item" data-harness="${esc(h.id)}" title="${esc([h.harness?.description || tildify(h.path) || tx("Only in the cluster: it has no file here."), s.why].filter(Boolean).join("\n\n"))}">
      <span class="dot ${s.dot}"></span>
      <span class="nav-text"><span class="nav-name">${esc(h.id)}</span><span class="nav-status">${esc(s.text)}</span></span></div>`;
}

const harnessById = (id) => factoryState.harnesses.find((h) => h.id === id);
/** A file's harness, `name` or `{ … }`, always as the second. */
const harnessOf = (h) => (typeof h === "string" ? { use: h } : h ?? null);
/** The factories of here that use a harness, by name. */
const harnessUsers = (id) => factoryState.list.filter((f) => [f.factory, ...(f.factory?.nodes ?? [])].some((x) => harnessOf(x?.harness)?.use === id)).map((f) => f.factory.name || f.id);

function openHarnessFile(id) {
  const S = curS(), h = harnessById(id);
  if (!S || !h) return;
  if (!h.path) return sys(S, tx("The harness {name} is only in the cluster: it has no file here.", { name: id }));
  editFactoryFile(S, h).catch((e) => sys(S, `✗ ${e}`));
}

/** Put a harness's file into the cluster on its own (a factory takes its harness along). */
async function deployHarness(id) {
  const S = curS();
  if (!S) return;
  try {
    const p = await invoke("cluster_harness", { action: "deploy", harness: id, check: true });
    const users = p.used_by?.length ? tx("Used there by {names}: the next runs start with the new one.", { names: p.used_by.join(", ") }) : "";
    if (p.state === "same") return sys(S, tx("— The harness {name} is in the cluster already, just as it is here.", { name: id }));
    if (!await askSure(p.state === "new" ? tx("Deploy the harness “{harness}” to the cluster {name}?", { harness: id, name: p.context }) : tx("Deploy the new version of the harness “{harness}” to the cluster {name}?", { harness: id, name: p.context }),
      { S, head: "", yes: p.state === "new" ? tx("Deploy") : tx("Replace it"), safe: p.state === "new", detail: users })) return;
    await invoke("cluster_harness", { action: "deploy", harness: id, version: p.version });
    sys(S, tx("— The harness {name} is in the cluster, which gets it ready now.", { name: id }));
    await loadFactories();
  } catch (e) { sys(S, tx("✗ The harness {name} wasn't deployed: {error}", { name: id, error: e })); }
}

async function buildHarness(id) {
  const S = curS();
  try {
    await invoke("cluster_harness", { action: "build", harness: id });
    if (S) sys(S, tx("— The cluster gets the harness {name} ready again: it looks up its image, or builds it.", { name: id }));
  } catch (e) { if (S) sys(S, `✗ ${e}`); }
}

async function deleteHarness(id) {
  const users = harnessUsers(id);
  const detail = [users.length ? tx("⚠ Used by {names}: no deploying without it.", { names: users.join(", ") }) : "", tx("Its file goes to the Trash. What's in the cluster stays there.")].filter(Boolean).join("\n");
  if (!await askSure(tx("Delete the harness “{name}”?", { name: id }), { yes: tx("Delete"), detail })) return;
  try { await invoke("harness_delete", { harness: id }); } catch (e) { const S = curS(); if (S) sys(S, `✗ ${e}`); }
  await loadFactories();
}

function harnessMenu(id, x, y) {
  const h = harnessById(id), s = h && harnessStatus(h), live = factoryState.cluster?.state === "connected";
  if (!h) return;
  contextMenu(x, y, [
    { head: id },
    ...(s.why ? [{ note: String(s.why).slice(0, 1200) }] : []),
    ...(h.path ? [{ label: tx("Edit file"), run: () => openHarnessFile(id) }] : []),
    ...(live && h.path && !h.error && !h.deployed?.same ? [{ label: tx("Deploy to cluster"), run: () => deployHarness(id) }] : []),
    ...(live && h.deployed ? [{ label: tx("Get ready again"), sub: tx("looks up its image, or builds it"), run: () => buildHarness(id) }] : []),
    ...(h.path ? ["-", { label: tx("Delete harness…"), run: () => deleteHarness(id) }] : []),
  ]);
}

document.addEventListener("click", (e) => {
  const at = e.target.closest?.("#factories-body");
  if (!at) return;
  const add = e.target.closest("[data-fa-new]"), h = e.target.closest("[data-harness]"), connect = e.target.closest("[data-fa-connect]");
  if (add) askFactoryName(add.dataset.faNew);
  else if (h) openHarnessFile(h.dataset.harness);
  else if (connect) { e.preventDefault(); const r = connect.getBoundingClientRect(); clusterMenu(r.left, r.bottom + 4); }
});
document.addEventListener("contextmenu", (e) => {
  const row = e.target.closest?.("#factories-body [data-harness]");
  if (!row) return;
  e.preventDefault();
  e.stopPropagation();
  harnessMenu(row.dataset.harness, e.clientX, e.clientY);
}, true);

document.addEventListener("click", (e) => {
  const row = e.target.closest?.("#factories-body [data-factory]");
  if (row) openFactory(row.dataset.factory);
});

// Right-click a factory in the sidebar.
document.addEventListener("contextmenu", (e) => {
  const row = e.target.closest?.("#factories-body [data-factory]");
  if (!row) return;
  e.preventDefault();
  e.stopPropagation();
  const id = row.dataset.factory;
  contextMenu(e.clientX, e.clientY, [
    { label: tx("Open"), run: () => openFactory(id) },
    { label: isPinned("factories", id) ? tx("Unpin") : tx("Pin to the top"), run: () => togglePin("factories", id) },
    ...(inCluster(id) || onSubstrate(id) || !factoryById(id)?.factory ? [] : ["-", { label: tx("Make a Substrate copy…"), run: () => substrateCopy(curS(), id) }]),
    ...(inCluster(id) ? [] : ["-",
      { label: tx("Export…"), run: () => exportFactories([id]) },
      "-",
      { label: tx("Delete factory…"), run: () => deleteFactory(id) }]),
  ]);
}, true);

// ---------- export and import (transfer.rs) ----------
/** Save factories (their files and diagram layouts) to a .pawfactories file you pick. */
async function exportFactories(ids) {
  const S = curS();
  if (!factoryState.loaded) await loadFactories();
  ids = (ids ?? factoryState.list.map((f) => f.id)).filter((id) => !inCluster(id));
  if (!ids.length) { if (S) sys(S, tx("— There are no factories to export.")); return null; }
  try {
    const path = await invoke("factories_export", { ids });
    if (path && S) {
      const names = ids.map((id) => factoryById(id)?.factory?.name || id);
      sys(S, names.length === 1 ? tx("— Exported the factory {name} to {path}.", { name: names[0], path: tildify(path) })
        : tx("— Exported {n} factories to {path}.", { n: names.length, path: tildify(path) }));
    }
    return path;
  } catch (e) {
    if (S) sys(S, `✗ ${e}`);
    return null;
  }
}

/** The id a factory gets beside one of the same id (as transfer.rs's free_id). */
function freeFactoryId(id, taken) {
  if (!taken.has(id)) return id;
  for (let n = 2; ; n++) if (!taken.has(`${id.slice(0, 60)}-${n}`)) return `${id.slice(0, 60)}-${n}`;
}

/** Import factories from a file you pick, after showing what's in it. Their
 *  triggers come in paused: a trigger runs commands on its own (watch). */
async function importFactories() {
  const S = curS();
  let items;
  try {
    items = await invoke("factories_import_pick");
  } catch (e) {
    if (S) sys(S, tx("✗ Couldn't import that file: {error}", { error: e }));
    return [];
  }
  if (!items) return [];
  if (!factoryState.loaded) await loadFactories();
  const bad = items.filter((x) => x.error);
  const good = items.filter((x) => !x.error);
  for (const x of bad) if (S) sys(S, tx("✗ {id} can't be imported: {error}", { id: x.id, error: x.error }));
  if (!good.length) return [];
  const line = (x) => `• ${x.name || x.id} (${x.id})${x.starts.length ? ` · ${tx("starts on its own: {how}", { how: x.starts.join(", ") })}` : ""}${x.exists ? ` · ${tx("one with this id is here already")}` : ""}`;
  const paused = good.some((x) => x.starts.length);
  const detail = good.map(line).join("\n") + (paused ? "\n" + tx("What starts them on their own comes in paused: look at each one, then Resume trigger.") : "");
  const q = good.length === 1 ? tx("Import the factory “{name}”?", { name: good[0].name || good[0].id }) : tx("Import {n} factories?", { n: good.length });
  if (!await askSure(q, { yes: tx("Import"), detail, head: "", safe: true })) return [];
  // The ones already here: over them, or beside them as copies.
  const clash = good.filter((x) => x.exists);
  let replace = false;
  if (clash.length) {
    const names = clash.map((x) => `“${x.name || x.id}”`).join(", ");
    replace = await askSure(clash.length === 1 ? tx("{names} is here already. Replace it?", { names }) : tx("{names} are here already. Replace them?", { names }),
      { yes: tx("Replace"), no: tx("Keep both (import as copies)"), detail: tx("Replacing changes their files; their runs and history stay.") });
  }
  // Pause first, so nothing starts between writing and pausing.
  const taken = new Set(factoryState.list.map((f) => f.id));
  const planned = good.map((x) => {
    const id = x.exists && replace ? x.id : freeFactoryId(x.id, taken);
    taken.add(id);
    return id;
  });
  const pause = async (ids) => { for (const id of ids) await invoke("factory_pause", { factory: id, paused: true }).catch(() => {}); };
  await pause(good.map((x, i) => x.starts.length ? planned[i] : null).filter(Boolean));
  let ids;
  try {
    ids = await invoke("factories_import", { takes: good.map((x) => ({ id: x.id, file: x.file, layout: x.layout ?? null, replace: x.exists && replace })) });
  } catch (e) {
    if (S) sys(S, `✗ ${e}`);
    return [];
  }
  // Got other ids than planned (the folder changed meanwhile): pause those too.
  await pause(ids.filter((id, i) => good[i].starts.length && id !== planned[i]));
  await loadFactories();
  if (S) {
    const names = ids.map((id, i) => (good[i].name || id) + (id !== good[i].id ? ` (${id})` : ""));
    sys(S, (ids.length === 1 ? tx("— Imported the factory {names}.", { names: names[0] }) : tx("— Imported {n} factories: {names}.", { n: ids.length, names: names.join(", ") })) +
      (paused ? " " + tx("Their triggers are paused until you resume them.") : ""));
  }
  if (ids.length === 1) await openFactory(ids[0]);
  return ids;
}

/** ⋯ beside + in the Factories sidebar. */
function factoriesMoreMenu(x, y) {
  contextMenu(x, y, [
    { label: tx("Import Factories…"), run: () => importFactories() },
    { label: tx("Export All Factories…"), run: () => exportFactories(null) },
    "-",
    factoryState.cluster ? { label: tx("Disconnect from {name}", { name: factoryState.cluster.context }), run: () => disconnectCluster() }
      : { label: tx("Connect to a Cluster…"), run: () => clusterMenu(x, y) },
  ]);
}

/** Pick the Kubernetes cluster whose factories show here, from kubectl's contexts. */
async function clusterMenu(x, y, then) {
  let list;
  try { list = await invoke("cluster_contexts"); }
  catch (e) { contextMenu(x, y, [{ head: tx("Connect to a Cluster") }, { note: String(e) }]); return; }
  contextMenu(x, y, [
    { head: tx("Connect to a Cluster") },
    { note: list.length ? tx("Paw reaches it with your kubectl sign-in. Paw's operator has to be installed there.") : tx("kubectl knows no cluster yet.") },
    ...list.map((name) => ({ label: name, run: async () => { if (await connectCluster(name)) then?.(); } })),
  ]);
}

async function connectCluster(name) {
  const S = curS();
  try {
    await invoke("cluster_connect", { context: name });
    await factoryState.loading;
    await loadFactories();
    if (S) boardSay(S, { text: tx("— Connected to the cluster {name}: its factories are in the sidebar.", { name }) });
    return true;
  } catch (e) {
    if (S) boardSay(S, { bad: true, text: tx("✗ Couldn't connect to the cluster {name}: {error}", { name, error: e }) });
    return false;
  }
}

/** How something you clicked on a factory's board went: there, under its
 *  buttons, and in the stream (which may be scrolled away or behind the
 *  timeline). text, or html for one with links. */
function boardSay(S, { text, html, bad = false }) {
  const last = S.lines.at(-1);
  if ((text ?? html) !== (last?.text ?? last?.html)) text != null ? sys(S, text) : info(S, html);
  if (!S.factory) return;
  S.said = { html: html ?? esc(text), bad };
  inPane(S, renderTaskView);
}
function boardQuiet(S) {
  if (!S.said) return;
  S.said = null;
  inPane(S, renderTaskView);
}

const deploying = new Set(); // ids of the factories on their way to the cluster

function deployButton(id) {
  const c = factoryState.cluster, busy = deploying.has(id);
  if (!onSubstrate(id)) return `<button class="tk-btn" data-fact="substrate" title="${esc(tx("Make a copy of this factory that runs in a Kubernetes cluster, each node in a sandbox of its own"))}">${tx("Make a Substrate copy")}</button>`;
  const title = c ? tx("Put this factory into the Kubernetes cluster {name}, as its file is now", { name: c.context }) : tx("Put this factory into a Kubernetes cluster, as its file is now");
  return `<button class="tk-btn${deployState(id) === "same" ? "" : " primary"}" data-fact="deploy"${busy ? " disabled" : ""} title="${esc(title)}">${busy ? tx("Deploying…") : tx("Deploy to cluster")}</button>`;
}

/** Copy a factory of this computer into one for Substrate, after saying what differs. */
async function substrateCopy(S, id) {
  const name = factoryById(id)?.factory?.name || id;
  if (S) boardQuiet(S);
  try {
    const { notes: n } = await invoke("factory_to_substrate", { factory: id, check: true });
    const out = [tx("“{name}” stays as it is.", { name })];
    if (n.dropped.includes("folder")) out.push(tx("Without its folder: each run starts with an empty project, or with a Git project you name in the file (project)."));
    if (n.dropped.includes("file")) out.push(tx("Without the files its trigger watches: a cluster doesn't see this computer's."));
    if (n.dropped.includes("watch")) out.push(tx("Without the command its trigger watches: that runs only on this computer."));
    if (n.no_trigger) out.push(tx("So nothing starts it by itself. Give it a schedule, a webhook or a topic if something should."));
    if (n.programs.length) out.push(tx("⚠ Its nodes name {programs}, which the harness basic doesn't have: give it one that does.", { programs: n.programs.join(", ") }));
    if (n.mac.length) out.push(tx("⚠ {programs} only exist on a Mac: nodes that need them fail there.", { programs: n.mac.join(", ") }));
    if (!await askSure(tx("Make a copy of “{name}” that runs on Substrate?", { name }), { S, head: "", yes: tx("Make the copy"), safe: true, detail: out.join("\n") })) return;
    const made = await invoke("factory_to_substrate", { factory: id });
    await factoryState.loading;
    await loadFactories();
    await openFactory(made.id);
  } catch (e) {
    if (S) boardSay(S, { bad: true, text: tx("✗ “{factory}” can't be copied for Substrate: {error}", { factory: name, error: e }) });
  }
}

/** What deploying means for this factory, from what the cluster said. */
function deployNotes(p) {
  const out = [];
  if (p.exists) out.push(tx("It replaces the version there. Runs that are going finish with the old one."));
  for (const h of p.harnesses ?? []) {
    if (h.state === "new") out.push(tx("Its harness {name} goes with it: the first run waits until the cluster has it ready.", h));
    if (h.state === "changed") out.push(h.used_by?.length ? tx("⚠ Its harness {name} changes in the cluster too, also for {names}.", { name: h.name, names: h.used_by.join(", ") }) : tx("Its harness {name} changes in the cluster too.", h));
  }
  for (const m of p.models ?? []) {
    out.push(m.why === "key" ? tx("⚠ The cluster has no key for {provider}: nodes with its models fail until the Secret {secret} is there.", { provider: m.provider, secret: m.secret })
      : tx("⚠ The cluster isn't set up for {provider}: nodes with its models fail.", { provider: m.provider }));
  }
  for (const s of p.missing_secrets ?? []) out.push(tx("⚠ The cluster doesn't have the secret {name} yet: requests that need it fail until the Secret {secret} is there.", s));
  if (p.secrets?.length) out.push(tx("Its nodes may use the cluster's secrets: {names}.", { names: p.secrets.join(", ") }));
  if (p.starts) out.push(tx("⚠ It starts runs by itself, from now on in the cluster too. Pause its trigger here if it should only run there."));
  out.push(p.project ? tx("Its nodes work on {git}.", { git: p.project }) : tx("Each run starts with an empty project (project: { git: … } in the file names one)."));
  if (p.own) out.push(tx("Your own skills and MCP servers aren't in the cluster: nodes go without them."));
  if (p.sandbox) out.push(tx("Its sandbox settings don't apply there: each node has a sandbox of its own."));
  return out;
}

/** Put a factory of this Mac into the connected cluster (asks first), or a new
 *  version of it. Not connected: pick the cluster, then go on. */
async function deployFactory(S, id, at) {
  if (deploying.has(id)) return;
  if (!factoryState.cluster) return clusterMenu(at.left, at.bottom + 4, () => deployFactory(S, id, at));
  const name = factoryById(id)?.factory?.name || id;
  const link = (to) => `<a href="#" class="task-link" data-open-factory="${esc(to)}" title="${esc(tx("Open this factory"))}">${esc(name)}</a>`;
  const args = { factory: id, model: defaultPawModel() || null };
  // Until it's there or not: no second one of the same.
  const busy = (on) => { deploying[on ? "add" : "delete"](id); renderFactoryTabs(); };
  boardQuiet(S);
  busy(true);
  try {
    const p = await invoke("cluster_deploy", { ...args, check: true });
    const cluster = esc(p.context);
    if (p.same) { boardSay(S, { html: tx("{factory} is in the cluster {name} already, just as it is here.", { factory: link(id), name: cluster }) }); return; }
    busy(false); // it waits for you now (asking again answers this one with no)
    const yes = await askSure(p.exists ? tx("Deploy the new version of “{factory}” to the cluster {name}?", { factory: name, name: p.context }) : tx("Deploy “{factory}” to the cluster {name}?", { factory: name, name: p.context }),
      { S, head: "", yes: p.exists ? tx("Replace it") : tx("Deploy"), safe: !p.exists, detail: deployNotes(p).join("\n") });
    if (!yes || deploying.has(id)) return;
    busy(true);
    const done = await invoke("cluster_deploy", { ...args, version: p.version });
    await factoryState.loading;
    await loadFactories();
    boardSay(S, { html: done.picked ? tx("✓ {factory} is in the cluster {name}. Run a task starts a run there.", { factory: link(id), name: cluster })
      : tx("{factory} is sent to the cluster {name}, but Paw's operator hasn't picked it up yet.", { factory: esc(name), name: cluster }) });
  } catch (e) {
    boardSay(S, { bad: true, text: tx("✗ “{factory}” wasn't deployed: {error}", { factory: name, error: e }) });
  } finally { busy(false); }
}

async function disconnectCluster() {
  try { await invoke("cluster_disconnect"); }
  catch (e) { const S = curS(); if (S) sys(S, `✗ ${e}`); }
  await factoryState.loading;
  await loadFactories();
}

/** Delete a factory, after asking: its runs stop, its trigger stops listening,
 *  its file and run history go to the Trash, and its tabs close. */
async function deleteFactory(id) {
  if (!factoryState.loaded) await loadFactories();
  const f = factoryById(id);
  if (!f) return false;
  if (inCluster(id)) {
    const S = curS();
    if (S) sys(S, tx("This factory runs in the cluster. Take it out there: {cmd}", { cmd: `kubectl --context ${factoryState.cluster?.context ?? "…"} -n paw delete factory ${plainId(id)}` }));
    return false;
  }
  const name = f.factory?.name || id;
  const going = onSubstrate(id) ? 0 : runsOf(id).filter((r) => r.state === "running").length;
  const detail = (going === 1 ? tx("Its run that's going stops. ") : going > 1 ? tx("Its {n} runs that are going stop. ", { n: going }) : "") +
    (onSubstrate(id) ? tx("Its file goes to the Trash, where you can put it back.") + (f.deployed ? " " + tx("The cluster keeps its copy and its runs.") : "")
      : tx("Its file and its run history go to the Trash, where you can put them back."));
  // Asked in the tab you're in (not the factory's own, which closes).
  if (!await askSure(tx("Delete the factory “{name}”?", { name }), { yes: tx("Delete"), detail })) return false;
  try {
    await invoke("factory_delete", { factory: id });
  } catch (e) {
    const S = curS();
    if (S) sys(S, `✗ ${e}`);
    return false;
  }
  for (const [rid, r] of factoryState.runs) if (r.factory === id) factoryState.runs.delete(rid);
  // Its tabs: the factory's own and its nodes'.
  for (const S of [...sessions.values()]) if (S.factory?.id === id || S.nodeOf?.factory === id) await closeSession(S.sid);
  // What was allowed for it, and its pin: a new factory may get the same id.
  const rules = settings.allow_rules ?? [];
  if (rules.some((r) => r.agent === `factory:${id}`)) {
    settings.allow_rules = rules.filter((r) => r.agent !== `factory:${id}`);
    await invoke("save_settings", { settings }).catch(() => {});
  }
  if (isPinned("factories", id)) togglePin("factories", id);
  await loadFactories();
  const S = curS();
  if (S && !S.factory) sys(S, tx("— factory {name} deleted: it's in the Trash.", { name }));
  return true;
}

/** + in the sidebar: name the new factory (or harness) in place, in its section. */
function askFactoryName(kind = "local") {
  const body = $("factories-body");
  if (!body) return;
  const head = body.querySelector(`[data-fa-sec="${kind}"] > .fa-sec-head`);
  const row = document.createElement("div");
  row.className = "nav-item fa-naming";
  const name = document.createElement("span");
  row.appendChild(name);
  if (head) head.after(row); else body.prepend(row);
  editInPlace(name, "", (text) => {
    row.remove();
    if (text) kind === "harness" ? newHarness(text) : newFactory(text, kind);
    renderFactoryNav();
  });
}

async function newHarness(name) {
  try {
    const id = await invoke("harness_new", { name });
    await factoryState.loading;
    await loadFactories();
    openHarnessFile(id);
  } catch (e) { const S = curS(); if (S) sys(S, `✗ ${e}`); }
}

function renderFactoryTabs() {
  renderFactoryNav();
  renderTabs();
  for (const P of panes.values()) {
    const S = sessions.get(P.sid);
    if (S?.factory) withPane(P, renderTaskView);
  }
}

const factoryById = (id) => factoryState.list.find((f) => f.id === id);
const runsOf = (id) => [...factoryState.runs.values()].filter((r) => r.factory === runsAs(id)).sort((a, b) => b.started_at - a.started_at);
/** A run's execution id, short: its UUID's first part. */
const shortRunId = (id) => String(id ?? "").split("-")[0];
/** The project folder a run works in. */
const runFolder = (r) => inCluster(r?.factory) ? tx("the cluster") : r?.folder || r?.def?.folder?.trim() || "~";
/** The folder a run works in, as a full path (like a tab's folder). */
const runFolderAbs = (r) => {
  const f = runFolder(r).replace(/\/+$/, "");
  return f === "~" ? homeDir : f.startsWith("~/") ? homeDir + f.slice(1) : f;
};

/** Keep an "always" decision for a factory in a folder (Settings lists it with Paw Agent's). */
async function saveFactoryRule(factory, folder, rule, label) {
  const agent = `factory:${factory}`;
  settings.allow_rules ??= [];
  if (settings.allow_rules.some((x) => x.agent === agent && x.folder === folder && x.rule === rule)) return;
  settings.allow_rules.push({ agent, folder, rule, label: label || rule });
  await invoke("save_settings", { settings }).catch(() => {});
}
const lastPart = (p) => String(p).replace(/\/+$/, "").split("/").pop() || p;
/** A run's own folder: ~/.paw/factories/<factory-id>/<execution-id>. */
const runDir = (r) => `${factoryState.dir}/${r.factory}/${r.id}`;

/** The run a factory tab shows: the one picked, else the latest. */
function shownRun(S) {
  const runs = runsOf(S.factory.id);
  return (S.factory.run && runs.find((r) => r.id === S.factory.run)) || runs[0] || null;
}

/** Do two versions of a factory have the same nodes, wired the same way? */
const sameShape = (a, b) => !!a && !!b &&
  JSON.stringify(a.nodes.map((n) => [n.id, n.needs ?? []])) === JSON.stringify(b.nodes.map((n) => [n.id, n.needs ?? []]));

// ---------- opening ----------
/** Open a factory's tab (or go to it), or make a new factory first. */
async function openFactory(id) {
  if (!factoryState.loaded) await loadFactories();
  id = localOf(id);
  const open = [...sessions.values()].find((S) => S.factory?.id === id);
  if (open) { select(open.sid); return open; }
  const S = await newSession("paw", { cwd: factoryState.dir || "~/.paw/factories", approval: "edits", factory: { id, run: null, selected: null } });
  return S;
}

async function newFactory(name, on = "local") {
  try {
    const id = await invoke("factory_new", { name, runs_on: on });
    await loadFactories();
    const S = await openFactory(id);
    if (S) {
      pushLine(S, { stream: "info", cls: "fa-guide", html: factoryGuideHtml(S), ts: Date.now() });
      refresh(S);
      // Open at the guide's start, not at the bottom of the output.
      requestAnimationFrame(() => [...document.querySelectorAll(".tl.info.fa-guide")].at(-1)?.scrollIntoView({ block: "start" }));
    }
    return S;
  } catch (e) {
    const S = curS();
    if (S) sys(S, `✗ ${e}`);
    return null;
  }
}

function factoryTabLabel(S) {
  const f = factoryById(S.factory.id);
  return f?.factory?.name || plainId(S.factory.id);
}

function factoryDotState(S) {
  const run = runsOf(S.factory.id)[0];
  if (run?.state === "running" || sessionState(S) === "running") return "running";
  return run?.state === "failed" ? "failed" : "idle";
}

function factoryBanner(S) {
  if (inCluster(S.factory.id)) {
    pushLine(S, { stream: "system", ts: Date.now(), text: tx("— factory {id} runs in the cluster {name}. Ask {agent} below about it; to change it, change its file and deploy it again.", { id: plainId(S.factory.id), name: factoryState.cluster?.context ?? "", agent: S.agent.name }) });
    return;
  }
  if (onSubstrate(S.factory.id)) {
    pushLine(S, { stream: "system", ts: Date.now(), text: tx("— factory {id} runs on Substrate: ask {agent} below to change it (nodes, prompts, harness, triggers), and deploy it to run it in the cluster.", { id: S.factory.id, agent: S.agent.name }) });
    return;
  }
  pushLine(S, { stream: "system", ts: Date.now(), text: tx("— factory {id}: ask {agent} below to change it (nodes, prompts, models, triggers). Run a task runs it in the background.", { id: S.factory.id, agent: S.agent.name }) });
}

/** Under a new factory's diagram: how to build it by talking to the agent. */
function factoryGuideHtml(S) {
  const agent = S.agent.name;
  const head = (t) => `<span class="help-h">${esc(t)}</span>`;
  const say = (t) => `  <span class="cmd">“${esc(t)}”</span>`;
  return [
    head(tx("Build this factory with {agent}", { agent })),
    `<span class="dim">${tx("It starts with one node. Tell {agent} below what the factory should do, in your own words: it writes the file and the diagram above follows.", { agent: esc(agent) })}</span>`,
    "",
    head(tx("Describe the process")),
    say(tx("When a customer email arrives, sort it, draft a reply and wait for my approval before sending it.")),
    say(tx("Check the repo every morning, update the dependencies, run the tests and open a pull request.")),
    "",
    head(tx("Change it step by step")),
    say(tx("Add a node after research that writes a summary.")),
    say(tx("Run the tests and fix in a loop until they pass.")),
    say(tx("Let the draft wait for my approval.")),
    say(tx("Ask me which project to work on before you start.")),
    say(tx("Use a different model for the summary node.")),
    "",
    head(tx("Start it on its own")),
    say(tx("Run it every day at 9:00.")),
    say(tx("Start a run when a webhook arrives.")),
    say(tx("Start a run when ./inbox changes.")),
    "",
    head(tx("Ask about it")),
    say(tx("What does this factory do?")),
    say(tx("Why did the last run fail?")),
    "",
    `<span class="dim">${tx("Run a task starts a run. Edit file opens the YAML if you'd rather write it yourself.")}</span>`,
  ].join("\n");
}

// ---------- the prompt: Paw Agent changes the factory file ----------
const FACTORY_FORMAT = `A factory file is YAML:
name: …            # required
description: …     # what it's for
runs_on: local     # local (the default): on this computer, with what's installed here. substrate: in a Kubernetes cluster, each node in a sandbox of its own; it has a harness, and no folder, no file or watch trigger and no wait for a file
folder: ~/path     # where the nodes work (default ~); not with runs_on: substrate
project: { git: "https://github.com/you/app.git", branch: main, push: true }   # only with runs_on: substrate, optional: the Git project each run starts with (without it: an empty one). push: a finished run's work goes back as the branch paw/<run>
model: provider/model   # default model for nodes
approval: auto     # level for nodes that change files: ask, edits, auto, full
trigger:           # optional: what starts runs on its own (any of these; Paw's background process watches them)
  every: 15m       # a run every so often
  at: "09:00, 17:30"   # a run at these times of day
  watch: "./check.sh"  # a run each time this command STARTS succeeding (it must fail in between); with watch, every is how often it's checked
  webhook: s3cret  # a run when something POSTs to http://127.0.0.1:4747/factories/<file name>; the body reaches the nodes (true: no secret); ?folder=~/path runs it in that project folder
  file: ./inbox    # a run when this file or folder changes
  topic: slack     # a run per event on this topic (slack/* = slack and everything under it; * = all); the event (topic, source, time, data) reaches the nodes. Plugins send them (the Scraper sends each new item on its scraper's topic: slack, confluence, github-pr-comments; data.source is the source's name), anything POSTs to http://127.0.0.1:4747/events/<topic>, and Paw sends factory/<id> when a run of that factory ends (to chain factories)
  match: "deploy|incident"   # with topic: only events whose JSON matches this regex (case-insensitive)
sandbox:           # optional: its nodes' sandbox (without it, Settings › Sandbox decides); a section turns it on unless enabled: false
  write: ["~/.cargo"]       # folders it may also change, besides the one it works in
  run: [git, gh, npm]       # only these programs may run (and their helpers)
  network: [git, gh]        # only these may use the network (true / false for all)
harness: basic     # only with runs_on: substrate, needed there: the tools in its nodes' sandboxes. A name: basic (Alpine with bash, git, curl, jq, python3, ripgrep) or a harness file's (~/.paw/harnesses/<name>.yaml, shared by factories). Or its own:
# harness:
#   use: node-tools           # where its tools come from, one of these four: a harness by name …
#   image: node:22            # … an image pulled from a registry (it has bash, git and tar) …
#   packages: [github-cli, nodejs, npm]   # … basic with more Alpine packages …
#   build: { from: "node:22-alpine", packages: [github-cli], run: "npm install -g pnpm" }   # … or an image the cluster builds (or build: { dockerfile: "FROM …" })
#   setup: npm ci             # a command run in the project before the agent starts, once per sandbox
#   egress: [registry.npmjs.org, "*.example.com"]   # hosts it may reach over HTTPS (without this only its model); setup needs them too
#   secrets: [github]         # sign-ins the cluster's administrator set up, by name; added to its requests on the way out (git and gh too), the agent never sees them. Never write a secret itself here
# A harness file has: name, description, one of image / build / packages, and optionally setup and egress (secrets stay in the factory).
parallel: 1        # optional: how many runs triggers and repeat may have going at once (default 1); Run a task (the view's button) always starts one. Each run has its own execution id (a UUID) and can work in its own project folder
repeat: true       # optional: start the next run when one finishes (or { after: 10s, on_failure: continue }); a failed run stops the loop unless on_failure: continue
nodes:             # required; ids use letters, digits, - and _
  - id: triage
    title: Short title
    description: What this node is for
    prompt: Complete instructions (the agent sees only this and its inputs)
    needs: [other-id]          # runs after these; their answers are its inputs
    join: all                  # or any: go on when the first input is done (needs 2+ inputs)
    when: { from: triage, matches: "critical|high" }   # a branch: run only if that answer matches (regex; also not_matches)
    model: anthropic/claude-sonnet-5-5
    edits: false               # only reads (default true); nodes that change files run one at a time
    approval: auto
    sandbox: { network: false }  # this node's own sandbox, over the factory's (same keys; { enabled: false } turns it off for this node)
    harness: { use: python-tools }   # with runs_on: substrate: this node's own, over the factory's key by key (secrets: [] = none for this node)
    skills: [name]             # only these skills (default all)
    tools: [read, search, list]  # only these built-in tools: read, edit, write, search, list, shell
    mcp: [server]              # only these MCP servers (default all that are on)
    timeout: 20m
    approve: true              # when it's done, the run waits for the user to approve its answer (they may edit it) or reject it; rejecting stops the run, or with a loop goes back for another round with their reasons
    loop: { back_to: fix, until: { matches: "verdict: approved" }, max: 3 }   # send the run back to an earlier node (or this one) until this node's answer matches; the nodes on the way run again and back_to gets this answer as feedback; on_max: continue goes on after the last round instead of failing
  - id: settle                 # a wait node: no prompt; holds the run until the command succeeds
    needs: [triage]
    wait: "curl -sf localhost:8080/health"
    every: 30s
    timeout: 10m
  - id: go-ahead               # wait until something happens (one of these): it resumes the run, once
    needs: [settle]
    wait: { approval: "Staging looks fine. Release it?" }   # the user approves (or rejects: the run stops)
    # wait: { file: deploy/done.flag }   # the file (or anything in the folder) changes after the node began to wait
    # wait: { webhook: true }            # something POSTs to http://127.0.0.1:4747/factories/<file name>/signal/<node id> (true, or a secret); the body is the node's answer
    # wait: { at: "09:00" }              # that time of day comes
    timeout: 1d
Nodes that don't need each other run side by side. A node whose inputs were all skipped is skipped too.
Asking the user: every agent node has an ask_user tool: it asks the user a question (with choices if useful) in Paw, notifies them, and waits for the answer. For a plan or result the user should sign off, use approve: true on that node (with loop: { back_to: <node>, max: N } and no until, a rejection sends it back with the user's reasons). Never make nodes wait for answer files, poll with sleep loops or call osascript for this.
Files: each run has its own folder for files nodes share (each node is told where); keep plans and state there, not in a fixed folder, since runs can go in parallel. A run works in the factory's folder, or in the one a webhook (?folder=) or Paw Agent (run_factory) gave it. When a factory needs something from the user to start (which project, what to do), make its first node ask with ask_user: the user answers in the view or in that node's session. Don't ask for it with files.
A run goes once through the nodes. Triggers start runs; wait nodes resume a run that's waiting for an event (an approval, a file, an alert's webhook, a time), and an event that comes when no run waits there, or again after it went on, is ignored. To react to events that start new work (a new commit, an alert, a file), prefer a trigger over a long wait node: a watch trigger whose command succeeds once per new event starts one run per event. Use repeat for a pipeline that should loop. Triggers start at most parallel runs of a factory at once; what fires beyond that waits its turn. The file name is the factory's id; each run is kept in ~/.paw/factories/<id>/<execution-id>/.`;

function factoryPrompt(S, text) {
  const f = factoryById(S.factory.id);
  // One in the cluster: its file isn't here, so it can only be talked about.
  if (inCluster(S.factory.id)) {
    const r = shownRun(S);
    const run = r && { id: r.id, state: r.state, note: r.note, nodes: r.nodes.map((n) => ({ id: n.id, state: n.state, round: n.round, error: n.error, result: String(n.result ?? "").slice(0, 2000) })) };
    return [
      `You're helping with a Paw factory: a pipeline of agent nodes. This one runs on the Kubernetes cluster ${factoryState.cluster?.context ?? ""}, as the resource factory/${plainId(S.factory.id)} in the namespace paw.`,
      FACTORY_FORMAT,
      `The factory as the cluster has it now (JSON):\n${JSON.stringify(f?.factory ?? r?.def ?? null)}`,
      run ? `The run the user is looking at (JSON):\n${JSON.stringify(run)}` : "",
      `What the user wants:\n${text}`,
      "Its file isn't on this computer, as far as you know. Don't change anything in the cluster yourself (no kubectl apply, edit, patch or delete). If they want the factory changed, say what to change in its YAML; they apply it.",
    ].filter(Boolean).join("\n\n");
  }
  const path = f?.path ?? `${factoryState.dir}/${S.factory.id}.yaml`;
  return [
    `You're helping with a Paw factory: a pipeline of agent nodes that Paw runs in the background. Its file is ${tildify(path)}.`,
    f?.error ? `The file has a problem right now: ${f.error}` : "",
    FACTORY_FORMAT,
    onSubstrate(S.factory.id) ? substratePrompt() : "",
    `What the user wants:\n${text}`,
    "If they want the factory changed, edit the file (keep it valid YAML in the format above), then say in a few lines what you changed. If they only ask something, answer without changing it.",
  ].filter(Boolean).join("\n\n");
}

/** What else to know of a factory that runs on Substrate: its harnesses, and that it's deployed by the user. */
function substratePrompt() {
  const list = factoryState.harnesses.map((h) => `- ${h.id}${h.path ? ` (${tildify(h.path)})` : " (only in the cluster)"}: ${h.error ? `can't be read: ${h.error}` : JSON.stringify(h.harness)}${h.deployed?.status?.state === "failed" ? `; the cluster couldn't get it ready: ${h.deployed.status.message}` : ""}`);
  return `This factory runs on Substrate. It changes in the cluster only when the user deploys it (Deploy to cluster), which takes its harness files along: never deploy it yourself or change anything in the cluster. ${list.length ? `The harness files there are:\n${list.join("\n")}\nChanging one changes every factory that uses it.` : "There are no harness files yet; if its tools would suit other factories too, make one in ~/.paw/harnesses."}`;
}

function factorySubmit(S, text, atts) {
  return sendToAgent(S, text, atts, { wrap: (x) => factoryPrompt(S, x) });
}

// ---------- the board ----------
/** What the board draws: a run picked from the list, or the run going, as it
 *  was when it started; otherwise the file as it is now, with the last run's
 *  states on its nodes when that run had the same nodes. */
function factoryPlan(S) {
  const f = factoryById(S.factory.id);
  const latest = runsOf(S.factory.id)[0] ?? null;
  const picked = S.factory.run ? runsOf(S.factory.id).find((r) => r.id === S.factory.run) : null;
  let run, def;
  if (picked) { run = picked; def = picked.def; }
  else if (latest?.state === "running") { run = latest; def = latest.def; }
  else {
    def = f?.factory ?? latest?.def;
    run = latest && (!f?.factory || sameShape(latest.def, f.factory)) ? latest : null;
  }
  if (!def) return null;
  // Which loop each node is in (the looping node's), for "round 2/3".
  const loopOf = new Map();
  for (const n of def.nodes) {
    if (!n.loop) continue;
    for (const id of loopRegion(def.nodes, n.loop.back_to, n.id)) loopOf.set(id, n);
  }
  const steps = def.nodes.map((n) => {
    const r = run?.nodes.find((x) => x.id === n.id);
    const lp = loopOf.get(n.id);
    const max = lp ? Math.min(Math.max(lp.loop.max ?? 3, 1), 20) : 0;
    return {
      badge: [lp && run && tx("round {n}/{max}", { n: Math.max(r?.round ?? 1, 1), max }), r?.question && tx("asks you"), r?.gate && tx("approve?")].filter(Boolean).join(" · "),
      id: n.id,
      title: n.title?.trim() || n.id,
      needs: n.needs ?? [],
      condFrom: n.when?.from ?? null,
      // A wait node at work is waiting on its check, not running an agent.
      state: waitOf(n)?.kind === "command" && r?.state === "running" ? "checking" : r?.state ?? "waiting",
      model: n.wait ? tx("waits") : (n.model || def.model || ""),
      edits: n.wait ? true : n.edits !== false,
      startedAt: r?.started_at ?? null,
      endedAt: r?.ended_at ?? null,
      // A wait node's check is a plain command: here never in the sandbox.
      sandbox: n.wait && !(onSubstrate(S.factory.id) && waitOf(n)?.kind === "command") ? "wait" : onSubstrate(S.factory.id) || nodePolicy(def, n).enabled ? "on" : "off",
    };
  });
  return { def, run, latest, steps, selected: S.factory.selected };
}

function renderFactoryView(S, host) {
  host.classList.remove("hidden");
  $("task-split")?.classList.remove("hidden");
  applyBoardSizes(host);
  if (host.dataset.dragging) return;
  if (!factoryState.loaded) {
    if (!factoryState.loading) loadFactories();
    host.dataset.shown = "";
    host.innerHTML = `<div class="tk-empty"><span class="spin-ch">${SPIN[spinFrame % SPIN.length]}</span> ${tx("Reading the factory…")}</div>`;
    return;
  }
  const f = factoryById(S.factory.id);
  const plan = factoryPlan(S);
  const run = plan?.run ?? (S.factory.run ? null : plan?.latest);
  const runs = runsOf(S.factory.id);
  const going = runs.filter((r) => r.state === "running").length;
  const state = run ? run.state : f?.error ? "failed" : "draft";
  const waiting = triggerOf(S.factory.id)?.waiting ?? 0;
  const where = deployState(S.factory.id);
  const stateText = (run ? `${RUN_STATE_TEXT[run.state] ?? run.state} · ${runProgress(run)}` : f?.error ? tx("can't run") : ["new", "offline"].includes(where) ? tx("not deployed") : tx("ready")) +
    (going > 1 ? ` · ${tx("{n} runs going", { n: going })}` : "") + (waiting ? ` · ${tx("{n} queued", { n: waiting })}` : "");
  const there = inCluster(S.factory.id), substrate = onSubstrate(S.factory.id);
  const runFolderNow = substrate ? tx("the cluster") : f?.factory?.folder?.trim() || "~";
  const buttons = [
    f?.factory && !["new", "offline"].includes(where) && `<button class="tk-btn${where === "changed" ? "" : " primary"}" data-fact="run" title="${esc(going ? tx("Start a run in {folder} (alongside the runs going)", { folder: runFolderNow }) : tx("Start a run in {folder}", { folder: runFolderNow }))}">${tx("Run a task")}</button>`,
    run?.state === "running" && `<button class="tk-btn" data-fact="stop" title="${esc(tx("Stop this task ({run})", { run: shortRunId(run.id) }))}">${tx("Stop task")}</button>`,
    f && !there && `<button class="tk-btn" data-fact="edit" title="${esc(tildify(f.path))}">${tx("Edit file")}</button>`,
    f?.factory && !there && deployButton(S.factory.id),
    // Last, away from Run a task: pausing stops the trigger from listening.
    triggerOf(S.factory.id) && `<button class="tk-btn" data-fact="pause" title="${esc(triggerOf(S.factory.id).paused ? tx("Let the trigger start runs again") : tx("Stop the trigger from starting runs (Run a task still works)"))}">${triggerOf(S.factory.id).paused ? tx("Resume trigger") : tx("Pause trigger")}</button>`,
  ].filter(Boolean).join("");
  const picker = runs.length ? `<select class="tk-in fa-runs" data-fact="pick" title="${esc(tx("Show a run"))}">${
    `<option value=""${S.factory.run ? "" : " selected"}>${tx("Latest run")}</option>` +
    runs.map((r) => `<option value="${esc(r.id)}"${S.factory.run === r.id ? " selected" : ""}>${esc(fmtWhen(r.started_at))} · ${esc(RUN_STATE_TEXT[r.state] ?? r.state)} · ${esc(lastPart(runFolder(r)))} · ${esc(shortRunId(r.id))}</option>`).join("")}</select>` : "";
  const head = `<div class="tk-head">
      <span class="tk-title fa-title" title="${esc([`id: ${S.factory.id}`, f?.factory?.description].filter(Boolean).join("\n"))}"><span class="fa-ico" aria-hidden="true"></span>${esc(f?.factory?.name || plainId(S.factory.id))}</span>${there || (substrate && factoryState.cluster) ? `<span class="fa-where" title="${esc(tx("Runs on the Kubernetes cluster {name}", { name: factoryState.cluster?.context ?? "" }))}">${esc(factoryState.cluster?.context ?? tx("cluster"))}</span>` : ""}
      <span class="tk-state st-${esc(state)}">${esc(stateText)}</span>${where === "changed" ? `<span class="tk-state fa-changed" title="${esc(tx("The file has changed since it was deployed. Runs start with what the cluster has."))}">${tx("changed since it was deployed")}</span>` : ""}
      ${picker}<span class="grow"></span>${buttons}
    </div>${S.said ? `<div class="tk-note fa-paused-note fa-said${S.said.bad ? " bad" : ""}" role="status"><span>${S.said.html}</span><button class="tk-btn" data-fact="said">${tx("Close")}</button></div>` : ""}${triggerOf(S.factory.id)?.paused ? `<div class="tk-note fa-paused-note"><span>${tx("The trigger is paused, so it isn't listening: only Run a task starts one.")}</span><button class="tk-btn primary" data-fact="pause">${tx("Resume trigger")}</button></div>` : ""}${clusterProblem(S.factory.id) ? `<div class="tk-note fa-paused-note bad"><span>${tx("The cluster can't run it as it is there: {error}", { error: esc(clusterProblem(S.factory.id)) })}</span></div>` : ""}${run?.note ? `<div class="tk-note">${esc(run.note)}</div>` : ""}`;
  let body;
  if (!f && !run) {
    const c = factoryState.cluster;
    body = there ? `<div class="tk-empty">${!c ? tx("This factory runs in a cluster, and Paw isn't connected to one. Connect with ⋯ beside Factories.")
      : c.state === "error" ? tx("Can't reach the cluster {name}: {error}", { name: esc(c.context), error: esc(c.error) })
      : c.state === "connecting" ? tx("Connecting…") : tx("There's no factory “{id}” in {dir} any more.", { id: esc(plainId(S.factory.id)), dir: esc(c.context) })}</div>`
      : `<div class="tk-empty">${tx("There's no factory “{id}” in {dir} any more.", { id: esc(S.factory.id), dir: esc(tildify(factoryState.dir)) })}</div>`;
  } else if (!plan) {
    body = `<div class="tk-empty fa-broken"><b>${tx("{file} can't be read.", { file: esc(there ? plainId(f.id) : `${f.id}.yaml`) })}</b><div class="tk-err">${esc(f.error ?? "")}</div><div class="tk-dim">${there ? tx("Fix its file and deploy it again.") : tx("Fix the file (Edit file), or ask {agent} below to fix it.", { agent: esc(S.agent.name) })}</div></div>`;
  } else {
    const vsplit = `<div class="tk-vsplit" title="${esc(tx("Drag to resize · double-click to reset"))}"></div>`;
    const loop = repeats(plan.def) ? " fa-loop" : "";
    // The diagram scales inside a box of its zoomed size (so the scrollbars fit it), with the zoom bar over it.
    const z = typeof S.factory.zoom === "number" ? S.factory.zoom : 1;
    // Unlocked: rulers over the view's top and left, and a hint.
    const open = S.factory.unlocked;
    const rulers = open ? `<canvas class="fa-ruler fa-ruler-x"></canvas><canvas class="fa-ruler fa-ruler-y"></canvas><div class="fa-ruler-corner"></div><div class="fa-edit-hint">${tx("Drag boxes and lines · click a line for its + handles · double-click adds or removes an elbow · ⌘Z undoes · ⌥ doesn't snap")}</div>` : "";
    const graph = `<div class="fa-graph-wrap${open ? " unlocked" : ""}"><div class="tk-graph fa-graph"><div class="fa-sizer"><div class="fa-zoom${loop}" data-zoom="${z}" style="transform: scale(${z})">${graphHtml(plan)}</div></div></div>${rulers}${zoomBarHtml(S)}</div>`;
    body = `<div class="tk-body">${graph}${vsplit}<aside class="tk-side">${factorySideHtml(S, plan, f)}</aside></div>`;
  }
  // Not under the user's typing (an answer, an approval) while the same run and
  // node are shown; another tab, run or node is drawn even if a box kept focus
  // (a click on the sidebar or the run picker doesn't always move it).
  const shown = ["factory", S.sid, S.factory.id, S.factory.run ?? "", plan?.selected ?? ""].join("|");
  const typing = host.contains(document.activeElement) && document.activeElement.matches("input, textarea");
  if (host.dataset.shown === shown && (typing || pickingRun(host))) return;
  host.dataset.shown = shown;
  // Keep where the graph was scrolled.
  const old = host.querySelector(".fa-graph");
  const scroll = old ? [old.scrollLeft, old.scrollTop] : null;
  const sideScroll = host.querySelector(".tk-side")?.scrollTop ?? 0;
  host.innerHTML = head + body;
  const g = host.querySelector(".fa-graph");
  if (g) {
    // Boxes where the layout puts them (now, before the first paint), and
    // the lines and their handles too, so there's no moment without them.
    placeNodes(g.querySelector(".fa-zoom"), S);
    drawFactoryEdges(g.querySelector(".fa-zoom"), S, plan);
    requestAnimationFrame(() => {
      drawFactoryEdges(g.querySelector(".fa-zoom"), S, plan);
      applyZoom(host, S);
      if (scroll) [g.scrollLeft, g.scrollTop] = scroll;
      drawRulers(host, S);
    });
  }
  const side = host.querySelector(".tk-side");
  if (side) side.scrollTop = sideScroll;
}

const repeats = (def) => !!def?.repeat && def.repeat !== false;

// ---------- zooming the diagram ----------
const ZOOM_STEPS = [0.25, 0.33, 0.5, 0.67, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];
const ZOOM_MIN = ZOOM_STEPS[0], ZOOM_MAX = ZOOM_STEPS.at(-1);
const clampZoom = (z) => Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z));

const LOCK_SVG = `<svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"><rect x="3" y="7" width="10" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>`;
const LOCK_OPEN_SVG = `<svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true"><rect x="3" y="7" width="10" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.5 7V5a2.5 2.5 0 0 1 4.9-.7" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>`;

function zoomBarHtml(S) {
  const fit = S.factory.zoom === "fit";
  const open = !!S.factory.unlocked;
  const L = layoutOf(S);
  const placed = L && (Object.keys(L.nodes ?? {}).length || Object.keys(L.ends ?? {}).length);
  return `<div class="fa-zoombar" role="toolbar" aria-label="${esc(tx("Zoom"))}">
    <button class="fa-zb fa-lock${open ? " on" : ""}" data-fact="lock" title="${esc(open ? tx("Lock the layout") : tx("Unlock the layout: move the boxes and where lines meet them"))}">${open ? LOCK_OPEN_SVG : LOCK_SVG}</button>
    ${open && placed ? `<button class="fa-zb" data-fact="layout-reset" title="${esc(tx("Put the boxes and lines back where Paw puts them"))}">${tx("Reset layout")}</button>` : ""}
    <span class="fa-zsep"></span>
    <button class="fa-zb" data-fact="zoom-out" title="${esc(tx("Zoom out (⌘− over the diagram)"))}">−</button>
    <button class="fa-zb fa-zpct" data-fact="zoom-100" title="${esc(tx("Actual size (⌘0 over the diagram)"))}">100%</button>
    <button class="fa-zb" data-fact="zoom-in" title="${esc(tx("Zoom in (⌘+ over the diagram)"))}">+</button>
    <button class="fa-zb${fit ? " on" : ""}" data-fact="zoom-fit" title="${esc(tx("Fit the diagram to the view"))}">${tx("Fit")}</button>
  </div>`;
}

/** The scale that shows the whole diagram in the view. */
function fitScale(g, inner) {
  // A free diagram: its boxes (its canvas can be as big as the view).
  // …and as far as its lines reach.
  const W = Math.max(Number(inner.dataset.boxW) || inner.offsetWidth, Number(inner.dataset.lineW) || 0);
  const H = Math.max(Number(inner.dataset.boxH) || inner.offsetHeight, Number(inner.dataset.lineH) || 0);
  if (!W || !H) return 1;
  return clampZoom(Math.min((g.clientWidth - 16) / W, (g.clientHeight - 16) / H, 2));
}

/** Scale the diagram to the tab's zoom (a number, or "fit"). `anchor`
 *  ({x, y} in the view, and the diagram point under it) stays put. */
function applyZoom(host, S, anchor = null) {
  const g = host.querySelector(".fa-graph"), sizer = g?.querySelector(".fa-sizer"), inner = sizer?.querySelector(".fa-zoom");
  if (!inner) return 1;
  const z = S.factory.zoom === "fit" ? fitScale(g, inner) : clampZoom(Number(S.factory.zoom) || 1);
  inner.style.transform = `scale(${z})`;
  inner.dataset.zoom = String(z);
  // An unlocked canvas fills the view at this zoom.
  if (inner.classList.contains("fa-free")) fitFree(inner);
  sizer.style.width = `${Math.ceil(inner.offsetWidth * z)}px`;
  sizer.style.height = `${Math.ceil(inner.offsetHeight * z)}px`;
  const pct = host.querySelector(".fa-zpct");
  if (pct) pct.textContent = `${Math.round(z * 100)}%`;
  host.querySelector('[data-fact="zoom-fit"]')?.classList.toggle("on", S.factory.zoom === "fit");
  if (anchor) {
    g.scrollLeft = sizer.offsetLeft + anchor.px * z - anchor.x;
    g.scrollTop = sizer.offsetTop + anchor.py * z - anchor.y;
  }
  drawRulers(host, S);
  return z;
}

/** Where a view point (relative to the view) is on the unscaled diagram. */
function zoomAnchor(host, x, y) {
  const g = host.querySelector(".fa-graph"), sizer = g?.querySelector(".fa-sizer");
  const z = Number(sizer?.firstElementChild?.dataset.zoom) || 1;
  if (!sizer) return null;
  return { x, y, px: (g.scrollLeft + x - sizer.offsetLeft) / z, py: (g.scrollTop + y - sizer.offsetTop) / z };
}

/** Set the zoom: a scale, "fit", or a step in or out ("in" / "out"); around a point, or the view's middle. */
function setZoom(S, host, to, at = null) {
  const g = host.querySelector(".fa-graph");
  if (!g) return;
  const now = Number(g.querySelector(".fa-zoom")?.dataset.zoom) || 1;
  let z = to;
  if (to === "in") z = ZOOM_STEPS.find((s) => s > now + 0.001) ?? ZOOM_MAX;
  else if (to === "out") z = [...ZOOM_STEPS].reverse().find((s) => s < now - 0.001) ?? ZOOM_MIN;
  S.factory.zoom = z === "fit" ? "fit" : clampZoom(z);
  const anchor = z === "fit" ? null : zoomAnchor(host, at?.x ?? g.clientWidth / 2, at?.y ?? g.clientHeight / 2);
  applyZoom(host, S, anchor);
  saveWorkspaceSoon();
}

/** ⌘-scroll, or a trackpad pinch (which comes as ctrl-scroll): zoom around the pointer. */
function factoryWheel(S, e, host) {
  if (!(e.ctrlKey || e.metaKey)) return;
  const g = e.target.closest?.(".fa-graph");
  if (!g) return;
  e.preventDefault();
  const now = Number(g.querySelector(".fa-zoom")?.dataset.zoom) || 1;
  const d = Math.max(-60, Math.min(60, e.deltaY));
  const r = g.getBoundingClientRect();
  setZoom(S, host, clampZoom(now * Math.exp(-d * 0.01)), { x: e.clientX - r.left, y: e.clientY - r.top });
}

/** ⌘+ / ⌘− / ⌘0 with the pointer over a factory's diagram: zoom it (true: handled). */
function factoryZoomKey(key) {
  const g = document.querySelector(".fa-graph:hover");
  if (!g) return false;
  for (const P of panes.values()) {
    const host = withPane(P, () => $("task-view"));
    const S = sessions.get(P.sid);
    if (host?.contains(g) && S?.factory) {
      setZoom(S, host, key === "0" ? 1 : key === "-" || key === "_" ? "out" : "in");
      return true;
    }
  }
  return false;
}

// ---------- laying the diagram out by hand ----------
// Unlocked (the lock in the zoom bar), the boxes can be dragged, and the dots
// where lines meet a box moved along its edges. Where you put them is the
// factory's layout, kept beside its runs (<id>/layout.json):
//   { v: 1, nodes: { id: { x, y } }, ends: { "from>to": { from: { side, t }, to: { side, t } } } }
// side is l, r, t or b, and t how far along that side (0…1). Boxes it doesn't
// place stay where Paw's columns put them.
const layoutOf = (S) => factoryById(S.factory.id)?.layout ?? null;
const END_FROM = { side: "r", t: 0.5 }, END_TO = { side: "l", t: 0.5 };
const GRID = 10, SNAP_PX = 6;
let factoryDragAt = 0; // a drag just ended: the click that follows doesn't select
let factoryPress = null; // the last press on a line or elbow (for double-clicks)

/** Free positions: when unlocked, or when the layout places boxes. Each box
 *  goes where it was saved, else where the columns had it. */
function placeNodes(zoomEl, S) {
  const saved = layoutOf(S)?.nodes ?? {};
  if (!S.factory.unlocked && !Object.keys(saved).length) return;
  const z = Number(zoomEl.dataset.zoom) || 1, zr = zoomEl.getBoundingClientRect();
  const at = [...zoomEl.querySelectorAll(".tk-node[data-step]")].map((n) => {
    const r = n.getBoundingClientRect(), p = saved[n.dataset.step];
    const ok = p && Number.isFinite(p.x) && Number.isFinite(p.y);
    return [n, ok ? Math.max(0, p.x) : (r.left - zr.left) / z, ok ? Math.max(0, p.y) : (r.top - zr.top) / z, n.offsetWidth];
  });
  zoomEl.classList.add("fa-free");
  for (const [n, x, y, w] of at) {
    Object.assign(n.style, { left: `${x}px`, top: `${y}px`, width: `${w}px` });
    zoomEl.appendChild(n);
  }
  zoomEl.querySelectorAll(".tk-col").forEach((c) => c.remove());
  fitFree(zoomEl);
}

/** A free diagram's size: around its boxes; unlocked, at least the whole
 *  board you see at this zoom, and while dragging, room past the last box. */
function fitFree(zoomEl, grow = false) {
  let w = 0, h = 0;
  for (const n of zoomEl.querySelectorAll(":scope > .tk-node")) {
    w = Math.max(w, parseFloat(n.style.left) + n.offsetWidth);
    h = Math.max(h, parseFloat(n.style.top) + n.offsetHeight);
  }
  // What Fit fits: the boxes, not the canvas around them.
  zoomEl.dataset.boxW = String(Math.ceil(w + 12));
  zoomEl.dataset.boxH = String(Math.ceil(h + 12));
  w += 12; h += 12;
  const g = zoomEl.closest(".fa-graph");
  if (g && zoomEl.closest(".fa-graph-wrap.unlocked")) {
    const z = Number(zoomEl.dataset.zoom) || 1, cs = getComputedStyle(g);
    const viewW = g.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    const viewH = g.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom);
    // Dragging: room past the last box, so a box can go further out.
    w = Math.max(w + (grow ? 160 : 0), Math.floor(viewW / z) - 1);
    h = Math.max(h + (grow ? 120 : 0), Math.floor(viewH / z) - 1);
  }
  // While dragging it only grows, so the view doesn't jump under the pointer.
  if (grow) { w = Math.max(w, parseFloat(zoomEl.style.width) || 0); h = Math.max(h, parseFloat(zoomEl.style.height) || 0); }
  zoomEl.style.width = `${Math.ceil(w)}px`;
  zoomEl.style.height = `${Math.ceil(h)}px`;
}

/** A box's place in the diagram's own (unscaled) space. */
function boxIn(zoomEl, el) {
  const z = Number(zoomEl.dataset.zoom) || 1, zr = zoomEl.getBoundingClientRect(), r = el.getBoundingClientRect();
  return { x: (r.left - zr.left) / z, y: (r.top - zr.top) / z, w: r.width / z, h: r.height / z };
}

/** The point on a box's side, and the way out of it. */
function endPoint(b, e) {
  const t = Math.min(1, Math.max(0, Number(e?.t ?? 0.5)));
  switch (e?.side) {
    case "l": return { x: b.x, y: b.y + t * b.h, nx: -1, ny: 0 };
    case "t": return { x: b.x + t * b.w, y: b.y, nx: 0, ny: -1 };
    case "b": return { x: b.x + t * b.w, y: b.y + b.h, nx: 0, ny: 1 };
    default: return { x: b.x + b.w, y: b.y + t * b.h, nx: 1, ny: 0 };
  }
}

/** The lines between nodes, each from and to its ends' points; unlocked, a
 *  dot at each end to move it. */
function drawLinks(g, S, plan) {
  const svg = g.querySelector(".tk-edges");
  if (!svg) return;
  const w = g.scrollWidth, h = g.scrollHeight;
  for (const s of [svg]) { s.setAttribute("width", w); s.setAttribute("height", h); s.setAttribute("viewBox", `0 0 ${w} ${h}`); }
  const ends = layoutOf(S)?.ends ?? {};
  const box = (id) => { const el = g.querySelector(`.tk-node[data-step="${CSS.escape(id)}"]`); return el && boxIn(g, el); };
  let paths = "", dots = "";
  for (const s of plan.steps) {
    const to = box(s.id);
    if (!to) continue;
    for (const n of s.needs) {
      const from = box(n);
      if (!from) continue;
      const key = `${n}>${s.id}`;
      const a = endPoint(from, ends[key]?.from ?? END_FROM), b = endPoint(to, ends[key]?.to ?? END_TO);
      // Out of each side along its way out, as far as half the distance that way.
      const k1 = Math.max(16, Math.abs((b.x - a.x) * a.nx + (b.y - a.y) * a.ny) / 2);
      const k2 = Math.max(16, Math.abs((a.x - b.x) * b.nx + (a.y - b.y) * b.ny) / 2);
      const live = stepView(s) === "running" || stepView(s) === "needs";
      const cond = s.condFrom === n ? " cond" : "";
      // Through its elbow points when it has some, else a curve between its ends.
      const elbows = bendsOf(S, key);
      const d = elbows ? polyPath([a, ...elbows, b]) : `M${a.x},${a.y} C${a.x + a.nx * k1},${a.y + a.ny * k1} ${b.x + b.nx * k2},${b.y + b.ny * k2} ${b.x},${b.y}`;
      const picked = S.factory.unlocked && S.factory.selLine === key ? " sel" : "";
      paths += `<path class="${live ? "live" : ""}${cond}${picked}" d="${d}"/>`;
      if (S.factory.unlocked) {
        dots += lineHandles(key, d, [a, ...(elbows ?? []), b], S);
        for (const [end, p] of [["from", a], ["to", b]]) dots += `<circle class="fa-anchor" r="4.5" cx="${p.x}" cy="${p.y}" data-edge="${esc(key)}" data-end="${end}"><title>${esc(tx("Drag along the box's edge"))}</title></circle>`;
      }
    }
  }
  svg.innerHTML = paths;
  return dots;
}

/** The handles over the boxes (the lines go under them): written once a
 *  drawing is done, with the loop lines' too. */
/** The diagram's area reaches as far as its lines do (an elbow dragged
 *  down, a loop's lane, a label), so the view scrolls to them; then the
 *  lines' canvas takes that size. */
function coverLines(g) {
  const svg = g.querySelector(".tk-edges");
  if (!svg) return;
  let b;
  try { b = svg.getBBox(); } catch { return; }
  // Room past the last line: the zoom bar and the hint sit over the bottom.
  const w = Math.ceil(b.x + b.width + 24), h = Math.ceil(b.y + b.height + 48);
  g.style.minWidth = b.width ? `${w}px` : "";
  g.style.minHeight = b.height ? `${h}px` : "";
  g.dataset.lineW = b.width ? String(w) : "";
  g.dataset.lineH = b.height ? String(h) : "";
  const W = g.scrollWidth, H = g.scrollHeight;
  svg.setAttribute("width", W); svg.setAttribute("height", H); svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
}

function writeHandles(g, S, markup) {
  let over = g.querySelector(":scope > .fa-anchors");
  if (!S.factory.unlocked) { over?.remove(); return; }
  const w = g.scrollWidth, h = g.scrollHeight;
  if (!over) { over = document.createElementNS("http://www.w3.org/2000/svg", "svg"); over.classList.add("fa-anchors"); g.appendChild(over); }
  over.setAttribute("width", w); over.setAttribute("height", h); over.setAttribute("viewBox", `0 0 ${w} ${h}`);
  over.innerHTML = markup;
}

// ---------- elbow points ----------
// A line can go through elbow points (layout.bends: {line: [{x, y}]}, a
// line being "from>to", or "loop:<node>" for a loop's line back). Unlocked:
// drag a line to bend it there, double-click it to add a point, double-click
// a point to take it away; right-click for the same, and to straighten it.

/** A line's elbow points, if it has its own. */
const bendsOf = (S, key) => { const b = layoutOf(S)?.bends?.[key]; return Array.isArray(b) && b.length ? b : null; };

/** A path through points, with rounded corners at the ones between. */
function polyPath(pts, r = 8) {
  let d = `M${pts[0].x},${pts[0].y}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const p = pts[i - 1], c = pts[i], n = pts[i + 1];
    const l1 = Math.hypot(c.x - p.x, c.y - p.y), l2 = Math.hypot(n.x - c.x, n.y - c.y);
    const rr = Math.min(r, l1 / 2, l2 / 2);
    if (!l1 || !l2 || rr < 0.5) { d += ` L${c.x},${c.y}`; continue; }
    d += ` L${c.x + (p.x - c.x) * rr / l1},${c.y + (p.y - c.y) * rr / l1} Q${c.x},${c.y} ${c.x + (n.x - c.x) * rr / l2},${c.y + (n.y - c.y) * rr / l2}`;
  }
  const e = pts[pts.length - 1];
  return `${d} L${e.x},${e.y}`;
}

/** A line's handles: a wide invisible path to grab it, its elbow dots, and
 *  when it's selected, a + in the middle of each stretch. */
function lineHandles(key, d, pts, S) {
  const k = esc(key);
  const sel = S?.factory.selLine === key;
  const at = esc(JSON.stringify(pts.map((p) => ({ x: Math.round(p.x * 10) / 10, y: Math.round(p.y * 10) / 10 }))));
  let out = `<path class="fa-hit${sel ? " sel" : ""}" d="${d}" data-line="${k}" data-pts="${at}"><title>${esc(tx("Click to select · drag to bend · double-click for an elbow point"))}</title></path>`;
  if (sel) {
    for (let i = 0; i < pts.length - 1; i++) {
      const a = pts[i], b = pts[i + 1];
      if (Math.hypot(b.x - a.x, b.y - a.y) < 30) continue;
      const mx = (a.x + b.x) / 2, my = (a.y + b.y) / 2;
      out += `<g class="fa-mid" data-line="${k}" data-seg="${i}" cx="${mx}" cy="${my}"><circle r="6" cx="${mx}" cy="${my}"/><path d="M${mx - 3},${my} H${mx + 3} M${mx},${my - 3} V${my + 3}"/><title>${esc(tx("Click or drag for an elbow point here"))}</title></g>`;
    }
  }
  for (let i = 1; i < pts.length - 1; i++) {
    const on = sel && S.factory.selBend === i - 1;
    out += `<circle class="fa-bend${on ? " sel" : ""}" r="${on ? 5 : 4}" cx="${pts[i].x}" cy="${pts[i].y}" data-line="${k}" data-i="${i - 1}"><title>${esc(tx("Click to select · drag to move · double-click to remove"))}</title></circle>`;
  }
  return out;
}

/** Where on the line's segments a point is nearest: the index to put an elbow at. */
function segmentAt(pts, p) {
  let best = 0, bestD = Infinity;
  for (let i = 0; i < pts.length - 1; i++) {
    const a = pts[i], b = pts[i + 1], dx = b.x - a.x, dy = b.y - a.y, l = dx * dx + dy * dy;
    const t = l ? Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / l)) : 0;
    const dd = Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
    if (dd < bestD) { bestD = dd; best = i; }
  }
  return best;
}

/** A point in the diagram's own (unscaled) space, from the pointer. */
function diagramPoint(zoomEl, ev) {
  const z = Number(zoomEl.dataset.zoom) || 1, zr = zoomEl.getBoundingClientRect();
  return { x: (ev.clientX - zr.left) / z, y: (ev.clientY - zr.top) / z };
}

/** The line's points as drawn now: its ends, and its elbows (its own, or a loop's lane corners). */
function currentPoints(zoomEl, key) {
  const el = zoomEl.querySelector(`.fa-anchors .fa-hit[data-line="${CSS.escape(key)}"]`);
  try { return JSON.parse(el?.dataset.pts || "null"); } catch { return null; }
}

/** Snap an elbow: in line with its neighbours (for right angles) when close, else to the grid. */
function snapBend(p, prev, next, tol) {
  const near = (v, list) => list.reduce((best, a) => (Math.abs(a - v) <= tol && (best == null || Math.abs(a - v) < Math.abs(best - v)) ? a : best), null);
  const x = near(p.x, [prev.x, next.x]), y = near(p.y, [prev.y, next.y]);
  return { x: x ?? Math.round(p.x / (GRID / 2)) * (GRID / 2), y: y ?? Math.round(p.y / (GRID / 2)) * (GRID / 2) };
}

/** Change a line's elbows (or the repeat line's lane) and draw and save it. */
function setBends(S, key, bends, save = true) {
  const L = structuredClone(layoutOf(S) ?? {});
  L.v = 1;
  L.bends ??= {};
  if (bends?.length) L.bends[key] = bends.map((p) => ({ x: Math.round(p.x), y: Math.round(p.y) }));
  else delete L.bends[key];
  const f = factoryById(S.factory.id);
  if (f) f.layout = L;
  if (save) saveLayout(S, L);
  return L;
}

/** Press on a line: an elbow there that follows the pointer (a click alone adds nothing). */
function dragLine(S, e, host, zoomEl, hit) {
  e.preventDefault();
  e.stopPropagation();
  const key = hit.dataset.line;
  const plan = factoryPlan(S);
  // The repeat line: its lane goes up or down.
  if (key === "repeat") {
    const y0 = Number(hit.dataset.lane) || 0, z = Number(zoomEl.dataset.zoom) || 1;
    let y = y0;
    follow(e, host, (ev, dx, dy) => {
      y = Math.max(0, ev.altKey ? y0 + dy / z : Math.round((y0 + dy / z) / (GRID / 2)) * (GRID / 2));
      const L = structuredClone(layoutOf(S) ?? {}); L.v = 1; L.repeat_y = y;
      const f = factoryById(S.factory.id); if (f) f.layout = L;
      drawFactoryEdges(zoomEl, S, plan);
    }, () => { saveLayout(S, layoutOf(S)); selectLine(S, "repeat"); }, () => selectLine(S, "repeat"));
    return;
  }
  const pts = currentPoints(zoomEl, key);
  if (!pts) return;
  // The stretch pressed on moves, parallel to itself: a level stretch up or
  // down, an upright one sideways (a slanted one with the pointer). Its ends
  // that are elbows move along; an end at a box stays, with a new corner
  // next to it (so a line without elbows moves as a whole, two corners added).
  const seg = segmentAt(pts, diagramPoint(zoomEl, e));
  const a = pts[seg], b = pts[seg + 1];
  const level = Math.abs(b.x - a.x) > 3 * Math.abs(b.y - a.y), upright = Math.abs(b.y - a.y) > 3 * Math.abs(b.x - a.x);
  const first = seg === 0, last = seg + 1 === pts.length - 1;
  const z = Number(zoomEl.dataset.zoom) || 1;
  let bends = pts.slice(1, -1);
  follow(e, host, (ev, dx, dy) => {
    let mx = level ? 0 : dx / z, my = upright ? 0 : dy / z;
    if (!ev.altKey) { mx = Math.round(mx / (GRID / 2)) * (GRID / 2); my = Math.round(my / (GRID / 2)) * (GRID / 2); }
    const move = (p) => ({ x: p.x + mx, y: p.y + my });
    const mid = [first ? move(a) : null, ...pts.slice(1, -1).map((p, j) => (j === seg - 1 || j === seg ? move(p) : p)), last ? move(b) : null].filter(Boolean);
    bends = mid;
    setBends(S, key, bends, false);
    drawFactoryEdges(zoomEl, S, plan);
  }, () => { setBends(S, key, bends); selectLine(S, key); }, () => selectLine(S, key));
}

/** Move an elbow point. */
function dragBend(S, e, host, zoomEl, dot) {
  e.preventDefault();
  e.stopPropagation();
  const key = dot.dataset.line, i = Number(dot.dataset.i);
  const pts = currentPoints(zoomEl, key);
  if (!pts) return;
  const bends = pts.slice(1, -1);
  const plan = factoryPlan(S);
  const z = Number(zoomEl.dataset.zoom) || 1;
  follow(e, host, (ev) => {
    const p = diagramPoint(zoomEl, ev);
    bends[i] = ev.altKey ? p : snapBend(p, pts[i], pts[i + 2], SNAP_PX / z);
    setBends(S, key, bends, false);
    drawFactoryEdges(zoomEl, S, plan);
  }, () => { setBends(S, key, bends); selectLine(S, key, i); }, () => selectLine(S, key, i));
}

/** A + in the middle of a selected line's stretch: click for an elbow there, or drag it. */
function dragMid(S, e, host, zoomEl, mid) {
  e.preventDefault();
  e.stopPropagation();
  const key = mid.dataset.line, seg = Number(mid.dataset.seg);
  const pts = currentPoints(zoomEl, key);
  if (!pts) return;
  const bends = pts.slice(1, -1);
  const p0 = { x: Number(mid.getAttribute("cx")), y: Number(mid.getAttribute("cy")) };
  bends.splice(seg, 0, p0);
  const plan = factoryPlan(S);
  const z = Number(zoomEl.dataset.zoom) || 1;
  follow(e, host, (ev) => {
    const p = diagramPoint(zoomEl, ev);
    bends[seg] = ev.altKey ? p : snapBend(p, [pts[0], ...bends][seg], [...bends, pts.at(-1)][seg + 1], SNAP_PX / z);
    setBends(S, key, bends, false);
    drawFactoryEdges(zoomEl, S, plan);
  }, () => { setBends(S, key, bends); selectLine(S, key, seg); }, () => { setBends(S, key, bends); selectLine(S, key, seg); });
}

/** A double press: on an elbow takes it away, on a line adds one there. */
function lineDouble(S, zoomEl, bend, hit, e) {
  const key = (bend ?? hit).dataset.line;
  if (key === "repeat") return;
  const pts = currentPoints(zoomEl, key);
  if (!pts) return;
  const bends = pts.slice(1, -1);
  let sel = null;
  if (bend) bends.splice(Number(bend.dataset.i), 1);
  else { const p = diagramPoint(zoomEl, e); sel = segmentAt(pts, p); bends.splice(sel, 0, p); }
  setBends(S, key, bends);
  selectLine(S, key, sel);
}

/** Select a line (and one of its elbows), or nothing; the side panel shows it. */
function selectLine(S, key, bend = null) {
  S.factory.selLine = key || null;
  S.factory.selBend = key && bend != null ? bend : null;
  if (key) {
    S.factory.selected = null;
    // Keys (⌫, Esc) go to the diagram, not the prompt.
    if (document.activeElement?.matches?.("textarea, input")) document.activeElement.blur();
  }
  renderTaskView();
}

/** Remove the selected elbow, or add one in the middle of the line's longest stretch. */
function editSelectedLine(S, what) {
  layoutHistory(S);
  const key = S.factory.selLine;
  const zoomEl = $("task-view")?.querySelector(".fa-zoom");
  const pts = key && zoomEl && currentPoints(zoomEl, key);
  if (!pts) return;
  const bends = pts.slice(1, -1);
  if (what === "straight") { setBends(S, key, null); return selectLine(S, key); }
  if (what === "remove" && S.factory.selBend != null) { bends.splice(S.factory.selBend, 1); setBends(S, key, bends); return selectLine(S, key); }
  if (what === "add") {
    let at = 0, len = -1;
    for (let i = 0; i < pts.length - 1; i++) { const l = Math.hypot(pts[i + 1].x - pts[i].x, pts[i + 1].y - pts[i].y); if (l > len) { len = l; at = i; } }
    bends.splice(at, 0, { x: (pts[at].x + pts[at + 1].x) / 2, y: (pts[at].y + pts[at + 1].y) / 2 });
    setBends(S, key, bends);
    selectLine(S, key, at);
  }
}

// ⌫ / Delete removes the selected elbow, Esc lets go of the selection.
document.addEventListener("keydown", (e) => {
  const S = curS();
  if (!S?.factory?.unlocked || !S.factory.selLine || document.activeElement?.matches?.("textarea, input, select, [contenteditable]")) return;
  if ((e.key === "Backspace" || e.key === "Delete") && S.factory.selBend != null) {
    e.preventDefault(); e.stopPropagation();
    editSelectedLine(S, "remove");
  } else if (e.key === "Escape") {
    e.preventDefault(); e.stopPropagation();
    selectLine(S, null);
  }
}, true);

/** The side panel for a selected line. */
function lineSideHtml(S, plan) {
  const key = S.factory.selLine;
  const title = (id) => plan.steps.find((x) => x.id === id)?.title ?? id;
  const what = key === "repeat" ? tx("The repeat line")
    : key.startsWith("loop:") ? tx("The loop back from {node}", { node: esc(title(key.slice(5))) })
    : tx("From {from} to {to}", { from: esc(title(key.split(">")[0])), to: esc(title(key.split(">")[1])) });
  const n = bendsOf(S, key)?.length ?? 0;
  const parts = [`<div class="tk-side-title">${tx("Connection")}</div>`, `<div>${what}</div>`];
  if (key === "repeat") {
    parts.push(`<div class="tk-dim">${tx("Drag it up or down.")}</div>`);
  } else {
    parts.push(`<div class="tk-dim">${n ? tx(n === 1 ? "{n} elbow point" : "{n} elbow points", { n }) : tx("No elbow points: it takes the shortest curve.")}</div>`);
    parts.push(`<div class="tk-row"><button class="tk-btn" data-fact="line-add">${tx("Add an elbow point")}</button>${S.factory.selBend != null ? `<button class="tk-btn" data-fact="line-remove">${tx("Remove the elbow point")}</button>` : ""}${n ? `<button class="tk-btn" data-fact="line-straight">${tx("Straighten the line")}</button>` : ""}</div>`);
    parts.push(`<div class="tk-hint">${tx("Drag a stretch of the line to move it; click or drag a + for an elbow point there. Click an elbow point to select it, then ⌫ removes it; a double-click adds or removes one too. ⌘Z undoes, Esc lets go.")}</div>`);
  }
  return parts.join("");
}

/** Right-click on a line or an elbow: add, remove, straighten. */
function factoryLineMenu(S, e) {
  if (!S.factory.unlocked) return false;
  layoutHistory(S);
  const zoomEl = e.target.closest?.(".fa-zoom");
  const dot = e.target.closest?.(".fa-bend"), hit = e.target.closest?.(".fa-hit");
  if (!zoomEl || (!dot && !hit)) return false;
  e.preventDefault();
  const key = (dot ?? hit).dataset.line;
  const redraw = () => drawFactoryEdges(zoomEl, S, factoryPlan(S));
  const p = diagramPoint(zoomEl, e);
  const items = [];
  if (key === "repeat") {
    items.push({ label: tx("Put the line back where Paw puts it"), run: () => { const L = structuredClone(layoutOf(S) ?? {}); delete L.repeat_y; saveLayout(S, L); redraw(); } });
  } else {
    const pts = currentPoints(zoomEl, key) ?? [];
    const bends = pts.slice(1, -1);
    if (dot) items.push({ label: tx("Remove this elbow point"), run: () => { bends.splice(Number(dot.dataset.i), 1); setBends(S, key, bends); redraw(); } });
    else items.push({ label: tx("Add an elbow point here"), run: () => { bends.splice(segmentAt(pts, p), 0, p); setBends(S, key, bends); redraw(); } });
    items.push({ label: tx("Straighten the line"), run: () => { setBends(S, key, null); redraw(); } });
  }
  contextMenu(e.clientX, e.clientY, items);
  return true;
}

// ---------- right-click on a node: its settings ----------
// The menu shows and changes the factory's file, not a run: a run keeps the
// settings it started with, so a change counts from the next one.

/** Which of the menu's choices a node's sandbox section is. */
function sandboxChoice(spec) {
  if (!spec) return "default";
  const said = ["write", "run", "network"].filter((k) => spec[k] != null);
  if (!said.length) return spec.enabled === false ? "off" : "on";
  return said.length === 1 && spec.network === false && spec.enabled !== false ? "offline" : "custom";
}

/** Right-click on a node: its model, sandbox, approval level…, as the file has them now. */
function factoryNodeMenu(S, e) {
  const box = e.target.closest?.(".fa-zoom .tk-node");
  if (!box) return false;
  e.preventDefault();
  const picked = selectionInTranscript();
  nodeMenu(S, box.dataset.step, e.clientX, e.clientY, picked ? ["-", ...selectionItems(picked)] : []);
  return true;
}

function nodeMenu(S, id, x, y, more = []) {
  const f = factoryById(S.factory.id), def = f?.factory;
  const node = def?.nodes.find((n) => n.id === id);
  const title = node?.title?.trim() || id;
  const editFile = f && !inCluster(S.factory.id) ? [{ label: tx("Edit file"), run: () => editFactoryFile(S, f).catch((err) => sys(S, `✗ ${err}`)) }] : [];
  const only = (note) => contextMenu(x, y, [{ head: title }, { note }, ...editFile, ...more]);
  if (inCluster(S.factory.id)) return only(tx("This factory runs in the cluster: change its file and deploy it again."));
  if (!node) return only(def || !f ? tx("This node isn't in the factory's file any more.") : tx("The factory's file can't be read: fix it first."));
  const substrate = onSubstrate(S.factory.id);
  const harnessItem = { check: false, label: tx("Harness"), sub: node.harness ? tx("its own") : def.harness ? tx("{what} (default)", { what: tx("the factory's") }) : tx("none"), run: () => openHarness(S, id) };
  if (node.wait && substrate && waitOf(node)?.kind === "command") {
    return contextMenu(x, y, [{ head: title }, { note: tx("It runs its command in a sandbox of its own, now and then.") }, harnessItem, "-", ...editFile, ...more]);
  }
  if (node.wait) return only(tx("A wait node runs no agent, so it has no model, sandbox or approval level."));

  const set = (key, value, quiet) => setNodeSetting(S, node, key, value, quiet);
  const back = { label: `‹ ${title}`, run: () => nodeMenu(S, id, x, y, more) };
  const byDefault = (what) => tx("{what} (default)", { what });
  const level = (l) => LEVEL_LABEL[l] ?? l;
  const reads = node.edits === false;
  const model = node.model?.trim() || "", approval = node.approval?.trim() || "";
  const usual = { model: def.model?.trim() || settings.models?.default || defaultPawModel(), approval: reads ? "plan" : def.approval?.trim() || "auto" };
  const sandbox = sandboxChoice(node.sandbox);
  const boxed = { default: byDefault(nodePolicy(def, null).enabled ? tx("On") : tx("Off")), on: tx("On"), offline: tx("On, no network"), off: tx("Off"), custom: tx("As written in the file") };
  // A loop without a condition ends when you approve: it can't do without.
  const mustApprove = !!node.loop && !node.loop.until;
  contextMenu(x, y, [
    { head: title },
    ...(nextRunOnly(S) ? [{ note: tx("Changes count from the next run; the run shown keeps the settings it started with.") }] : []),
    { check: false, label: tx("Model"), sub: `${model ? modelShort(model) : byDefault(usual.model ? modelShort(usual.model) : tx("none"))} ›`, run: () => nodeModelMenu(node, def, model, usual.model, back, set, x, y) },
    // On Substrate every node has a sandbox; what's in it is the harness.
    substrate ? harnessItem : { check: false, label: tx("Sandbox"), sub: `${boxed[sandbox]} ›`, run: () => nodeSandboxMenu(S, node, def, sandbox, boxed, back, set, x, y) },
    // A node that only reads is at Plan; a level of its own in the file would still count, so it can be taken back.
    { check: false, label: tx("Approval level"), sub: `${approval ? level(approval) : byDefault(level(usual.approval))} ›`, disabled: reads && !approval, run: () => nodeApprovalMenu(node, def, approval, usual.approval, back, set, x, y) },
    "-",
    // A level of its own wins over edits: false in the runner, so it goes when the node becomes a reader.
    { check: reads, label: tx("Only reads, changes no files"), sub: reads && approval && approval !== "plan" ? tx("but its approval level lets it") : "",
      run: async () => { if (reads || !approval || await set("approval", null, true)) await set("edits", reads); } },
    { check: !!node.approve, label: tx("Waits for me to approve its answer"), sub: mustApprove ? tx("its loop needs it") : "", disabled: mustApprove, run: () => set("approve", !node.approve) },
    "-",
    ...editFile.map((it) => ({ check: false, ...it })),
    ...more,
  ]);
}

/** The board shows a run with settings of its own (going, picked, or one you could retry). */
function nextRunOnly(S) {
  const run = factoryPlan(S)?.run;
  return !!run && (run.state !== "done" || run.id === S.factory.run);
}

function nodeModelMenu(node, def, model, usual, back, set, x, y) {
  const from = def.model?.trim() ? tx("from the factory: {what}", { what: usual }) : usual ? tx("from Settings: {what}", { what: usual }) : tx("none");
  const items = [back, "-", { check: !model, label: tx("Default"), sub: from, run: () => set("model", null) }];
  const groups = modelsByProvider();
  // Its model is hidden, or its provider isn't connected: still shown as the one set.
  if (model && !visibleModels().includes(model)) items.push({ check: true, label: model, sub: tx("not offered now"), run: () => {} });
  for (const [p, list] of groups) {
    items.push({ head: providerName(p) });
    for (const m of list) items.push({ check: m === model, label: modelShort(m), run: () => set("model", m) });
  }
  if (!groups.length) items.push("-", { label: tx("Connect a provider in Settings…"), run: () => invoke("open_preferences", { tab: "agents" }) });
  contextMenu(x, y, items);
}

/** A choice in a stacked menu: the one set has a ✓. */
const choice = (on, label, sub, run) => ({ label: (on ? "✓ " : "\u2003") + label, sub, run });

function nodeSandboxMenu(S, node, def, now, names, back, set, x, y) {
  const say = (p) => (p.enabled ? sandboxSummary(p) : tx("No sandbox"));
  const base = nodePolicy(def, null);
  const pick = (value) => async () => {
    // Folders, programs or a network list written by hand: gone from the file with this.
    if (now === "custom" && !await askSure(tx("Replace the sandbox rules of “{node}”?", { node: node.title?.trim() || node.id }),
      { S, yes: tx("Replace"), detail: tx("The file has rules of its own for this node: {rules}", { rules: say(nodePolicy(def, node)) }) })) return;
    await set("sandbox", value);
  };
  const on = { enabled: true }, offline = { enabled: true, network: false };
  contextMenu(x, y, [
    back, "-",
    choice(now === "default", tx("Default"), (def.sandbox ? tx("from the factory: {what}", { what: say(base) }) : tx("from Settings: {what}", { what: say(base) })), pick(null)),
    choice(now === "on", names.on, say(sandboxOver(base, on)), pick(on)),
    choice(now === "offline", names.offline, say(sandboxOver(base, offline)), pick(offline)),
    choice(now === "off", names.off, tx("its commands and file changes aren't held to its folder"), pick({ enabled: false })),
    ...(now === "custom" ? [choice(true, names.custom, say(nodePolicy(def, node)), () => {})] : []),
  ], { stack: true });
}

function nodeApprovalMenu(node, def, approval, usual, back, set, x, y) {
  const label = LEVEL_LABEL[usual] ?? usual;
  const from = node.edits === false ? tx("it only reads: {what}", { what: label }) : def.approval?.trim() ? tx("from the factory: {what}", { what: label }) : label;
  contextMenu(x, y, [
    back, "-",
    choice(!approval, tx("Default"), from, () => set("approval", null)),
    ...APPROVAL_LEVELS.map((l) => choice(l === approval, LEVEL_LABEL[l], PAW_APPROVAL_TEXT[l], () => set("approval", l))),
  ], { stack: true });
}

/** Change one setting of a node in the factory's file (null: back to the default).
 *  quiet: another change follows, which says it. Did it work? */
async function setNodeSetting(S, node, key, value, quiet = false, failed = (err) => sys(S, `✗ ${err}`)) {
  try {
    await invoke("factory_set_node", { factory: S.factory.id, node: node.id, key, value });
  } catch (err) {
    failed(err);
    return false;
  }
  // The board shows a run as it started: say that the file changed.
  if (!quiet && nextRunOnly(S)) sys(S, onSubstrate(S.factory.id) ? tx("— {node}: changed in the factory's file; deploy it, and it counts from the next run.", { node: node.title?.trim() || node.id })
    : tx("— {node}: changed in the factory's file; it counts from the next run.", { node: node.title?.trim() || node.id }));
  await factoryState.loading; // one that began before the change
  await loadFactories();
  return true;
}

// ---------- a node's harness: its editor, in the side panel ----------
const HARNESS_LISTS = ["packages", "egress", "secrets"];
const HARNESS_KEYS = ["setup", "egress", "secrets"];
// Where its tools come from is one thing: one of these.
const HARNESS_TOOLS = ["use", "image", "build", "packages"];
const harnessText = (key, v) => (v == null ? "" : HARNESS_LISTS.includes(key) ? v.join(", ") : v.replace(/\n$/, ""));
const harnessWords = (text) => [...new Set(String(text ?? "").split(/[\s,]+/).filter(Boolean))];

/** Where a harness's tools come from, as the editor's choice has it. */
function toolsChoice(h) {
  if (h?.use != null) return `use:${h.use}`;
  if (h?.image != null) return "image";
  if (h?.build?.dockerfile != null) return "dockerfile";
  if (h?.build != null) return "build";
  return h?.packages != null ? "packages" : "";
}

/** The same in a few words. */
function toolsText(h) {
  if (h?.use != null) return h.use;
  if (h?.image != null) return h.image;
  if (h?.build != null) return h.build.dockerfile != null ? tx("a Dockerfile of its own") : [h.build.from ?? "basic", ...(h.build.packages ?? [])].join(" + ") + (h.build.run?.trim() ? ` + ${tx("commands")}` : "");
  return h?.packages?.length ? ["basic", ...h.packages].join(" + ") : "basic";
}

/** Harness in a node's menu: its editor, with what the file has now. */
function openHarness(S, id) {
  const node = factoryById(S.factory.id)?.factory?.nodes.find((n) => n.id === id);
  if (!node) return;
  S.factory.selected = id;
  S.factory.selLine = null;
  S.factory.selBend = null;
  // Changes you began and haven't saved are still there.
  if (S.factory.harness?.node !== id) {
    const h = harnessOf(node.harness);
    S.factory.harness = { node: id, error: "", own: {}, text: {
      tools: toolsChoice(h), image: h?.image ?? "", packages: harnessText("packages", h?.packages), from: h?.build?.from ?? "", added: harnessText("packages", h?.build?.packages), run: h?.build?.run ?? "", dockerfile: h?.build?.dockerfile ?? "",
    } };
    for (const k of HARNESS_KEYS) {
      S.factory.harness.own[k] = h?.[k] != null;
      S.factory.harness.text[k] = harnessText(k, h?.[k]);
    }
  }
  if (document.activeElement?.matches?.("textarea, input")) document.activeElement.blur();
  renderTaskView();
  $("task-view")?.querySelector("[data-fact-in='harness.tools']")?.focus();
}

/** The cursor into a field, after what's in it. */
function toField(el) {
  el?.focus();
  el?.setSelectionRange?.(el.value.length, el.value.length);
}

function harnessEditHtml(S, def, node) {
  const ed = S.factory.harness, base = harnessOf(def.harness);
  const plain = `spellcheck="false" autocapitalize="off" autocorrect="off"`;
  const line = (key, example) => `<input class="tk-in" data-fact-in="harness.${key}" value="${esc(ed.text[key])}" placeholder="${esc(example)}" ${plain}>`;
  const area = (key, example, rows = 4) => `<textarea class="tk-in tk-prompt fa-setup" rows="${rows}" data-fact-in="harness.${key}" placeholder="${esc(example)}" ${plain}>\n${esc(ed.text[key])}</textarea>`;
  const field = (key, label, hint, input) => {
    const theirs = base?.[key] != null && !ed.own[key];
    // The factory has one: the node goes with it, or has its own.
    const pick = base?.[key] == null ? "" : `<label class="tk-check"><input type="checkbox" data-fact="harness-base" data-key="${key}"${theirs ? " checked" : ""}> ${tx("As the factory has it")}</label>`;
    const said = harnessText(key, base?.[key]);
    return `<label class="tk-lbl">${label}</label>${pick}${theirs ? `<div class="${key === "setup" ? "tk-pre" : "tk-dim"}">${said.trim() ? esc(said) : tx("none")}</div>` : `${input}<div class="tk-dim">${hint}</div>`}`;
  };
  // Empty means none where the factory has something.
  const hintOf = (key, example) => (base?.[key] != null ? tx("none") : example);
  const now = ed.text.tools;
  const named = ["basic", ...factoryState.harnesses.filter((h) => !h.error).map((h) => h.id)];
  if (now.startsWith("use:") && !named.includes(now.slice(4))) named.push(now.slice(4));
  const opt = (v, text) => `<option value="${esc(v)}"${v === now ? " selected" : ""}>${esc(text)}</option>`;
  const tools = `<label class="tk-lbl">${tx("Tools")}</label><select class="tk-in" data-fact-in="harness.tools">
      ${opt("", base ? tx("As the factory has it: {what}", { what: toolsText(base) }) : tx("Choose one…"))}
      <optgroup label="${esc(tx("Harnesses"))}">${named.map((n) => opt(`use:${n}`, n)).join("")}</optgroup>
      <optgroup label="${esc(tx("Its own"))}">${opt("image", tx("An image from a registry"))}${opt("packages", tx("basic, with more packages"))}${opt("build", tx("An image to build"))}${opt("dockerfile", tx("A Dockerfile"))}</optgroup></select>`;
  const more = {
    image: `${line("image", "artifactory.example.com/team/tools:1.4")}<div class="tk-dim">${tx("Any Docker image with bash, git and tar. The cluster pulls it.")}</div>`,
    packages: `${line("packages", "github-cli, nodejs, npm")}<div class="tk-dim">${tx("From Alpine Linux, with commas between. bash, git, curl, jq, python3 and ripgrep are always there.")}</div>`,
    build: `<div class="tk-dim">${tx("Starts from this image")}</div>${line("from", "basic")}<div class="tk-dim">${tx("Packages of its Linux, with commas between")}</div>${line("added", "github-cli")}<div class="tk-dim">${tx("Commands after that")}</div>${area("run", "npm install -g pnpm", 3)}`,
    dockerfile: `${area("dockerfile", "FROM node:22-alpine\nRUN apk add --no-cache bash git github-cli", 7)}<div class="tk-dim">${tx("The cluster builds it. It needs bash, git and tar, and can't COPY files of yours.")}</div>`,
  }[now] ?? (now === "use:basic" ? `<div class="tk-dim">${tx("Alpine Linux with bash, git, curl, jq, python3 and ripgrep.")}</div>` : "");
  return `<div class="tk-side-title">${esc(node.title?.trim() || node.id)} · ${tx("Harness")}</div>
    <div class="tk-dim">${tx("What this node's sandbox has in the cluster.")}</div>
    ${tools}${more}
    ${field("setup", node.wait ? tx("Before its first check") : tx("Before the agent starts"), tx("Commands run in the project, once in each new sandbox."), area("setup", hintOf("setup", "npm ci")))}
    ${field("egress", tx("Hosts it may reach"), tx("Over HTTPS, besides its model. *.example.com is every name right under it."), line("egress", hintOf("egress", "registry.npmjs.org")))}
    ${field("secrets", tx("Secrets"), tx("The names the cluster knows them by, never a secret itself. The agent can use them but not read them."), line("secrets", hintOf("secrets", "github")))}
    ${ed.error ? `<div class="tk-err">${esc(ed.error)}</div>` : ""}
    <div class="tk-row"><button class="tk-btn primary" data-fact="harness-save"${ed.busy ? " disabled" : ""}>${tx("Save")}</button><button class="tk-btn" data-fact="harness-cancel">${tx("Cancel")}</button></div>`;
}

/** What the editor's fields say, as the file has it (null: no harness of its own).
 *  Empty is "none" where the factory has something, else it isn't written. */
function harnessValue(ed, def, node) {
  const out = {}, base = harnessOf(def.harness), h = harnessOf(node.harness), t = ed.text;
  if (h?.agent != null) out.agent = h.agent;
  if (t.tools.startsWith("use:")) out.use = t.tools.slice(4);
  else if (t.tools === "image") out.image = t.image.trim();
  else if (t.tools === "packages") out.packages = harnessWords(t.packages);
  else if (t.tools === "dockerfile") out.build = { dockerfile: t.dockerfile };
  else if (t.tools === "build") {
    out.build = {};
    if (t.from.trim() && t.from.trim() !== "basic") out.build.from = t.from.trim();
    if (harnessWords(t.added).length) out.build.packages = harnessWords(t.added);
    if (t.run.trim()) out.build.run = t.run;
  }
  for (const k of HARNESS_KEYS) {
    if (base?.[k] != null && !ed.own[k]) continue;
    const v = HARNESS_LISTS.includes(k) ? harnessWords(t[k]) : t[k].trim() ? t[k] : "";
    if (v.length || base?.[k] != null) out[k] = v;
  }
  return Object.keys(out).length ? out : null;
}

async function saveHarness(S) {
  const ed = S.factory.harness;
  const def = factoryById(S.factory.id)?.factory, node = def?.nodes.find((n) => n.id === ed?.node);
  if (!node || ed.busy) return;
  ed.busy = true;
  ed.error = "";
  const saved = await setNodeSetting(S, node, "harness", harnessValue(ed, def, node), false, (err) => { ed.error = String(err); });
  ed.busy = false;
  if (saved && S.factory.harness === ed) S.factory.harness = null;
}

async function saveLayout(S, L, { history = true } = {}) {
  const f = factoryById(S.factory.id);
  if (f) f.layout = L;
  // Undo: the layout before this change goes on the factory's history.
  if (history) {
    const h = layoutHistory(S), now = JSON.stringify(L ?? null);
    if (now !== h.current) { h.undo.push(h.current); if (h.undo.length > 100) h.undo.shift(); h.redo = []; h.current = now; }
  }
  await invoke("factory_set_layout", { factory: S.factory.id, layout: L }).catch((e) => { const T = curS(); if (T) sys(T, `✗ ${e}`); });
}

// ---------- undo and redo ----------
// Each factory's layout changes (boxes, line ends, elbows, Reset layout)
// can be undone with ⌘Z and redone with ⇧⌘Z, while the diagram has the
// keys (not the prompt). The history starts when you start editing.
const layoutHistories = new Map(); // factory id -> { undo: [json], redo: [json], current: json }
/** The factory's history, begun from its layout as it is now (call before a change). */
function layoutHistory(S) {
  let h = layoutHistories.get(S.factory.id);
  if (!h) layoutHistories.set(S.factory.id, (h = { undo: [], redo: [], current: JSON.stringify(layoutOf(S) ?? null) }));
  return h;
}
function undoLayout(S, redo = false) {
  const h = layoutHistories.get(S.factory.id);
  const from = redo ? h?.redo : h?.undo, to = redo ? h?.undo : h?.redo;
  if (!from?.length) return false;
  to.push(h.current);
  h.current = from.pop();
  const L = JSON.parse(h.current);
  S.factory.selLine = null;
  S.factory.selBend = null;
  saveLayout(S, L, { history: false });
  renderTaskView();
  return true;
}
document.addEventListener("keydown", (e) => {
  const S = curS();
  if (!S?.factory || !primaryKey(e) || e.altKey || otherKey(e) || e.code !== "KeyZ") return;
  if (document.activeElement?.matches?.("textarea, input, select, [contenteditable]")) return;
  if (undoLayout(S, e.shiftKey)) { e.preventDefault(); e.stopPropagation(); }
}, true);

/** Unlocked: press on a box to move it, or on a line's dot to move that end. */
function factoryPointer(S, e, host) {
  if (e.button !== 0 || !S.factory.unlocked) return;
  const zoomEl = e.target.closest?.(".fa-zoom");
  if (!zoomEl?.classList.contains("fa-free")) return;
  // Editing the diagram: its history from here, and ⌘Z for it, not the prompt.
  layoutHistory(S);
  if (document.activeElement?.matches?.("textarea, input")) document.activeElement.blur();
  const dot = e.target.closest(".fa-anchor");
  if (dot) return dragEnd(S, e, host, zoomEl, dot);
  const bend = e.target.closest(".fa-bend"), hit = e.target.closest(".fa-hit"), mid = e.target.closest(".fa-mid");
  // A second press on the same line or elbow soon after: a double-click
  // (counted here: a press that may start a drag keeps WebKit from sending one).
  const target = bend ? `b:${bend.dataset.line}:${bend.dataset.i}` : hit ? `l:${hit.dataset.line}` : null;
  if (target) {
    const now = Date.now(), last = factoryPress;
    factoryPress = { target, t: now, x: e.clientX, y: e.clientY };
    if (last?.target === target && now - last.t < 450 && Math.hypot(e.clientX - last.x, e.clientY - last.y) < 8) {
      factoryPress = null;
      e.preventDefault();
      return lineDouble(S, zoomEl, bend, hit, e);
    }
  }
  if (mid) return dragMid(S, e, host, zoomEl, mid);
  if (bend) return dragBend(S, e, host, zoomEl, bend);
  if (hit) return dragLine(S, e, host, zoomEl, hit);
  // A press on empty space: nothing selected.
  if (!e.target.closest(".tk-node") && S.factory.selLine) selectLine(S, null);
  const node = e.target.closest(".tk-node");
  if (node) dragBox(S, e, host, zoomEl, node);
}

/** Follow the pointer until it's let go (moves of 3px or more count); not
 *  moved, it was a click (`click`). */
function follow(e, host, move, done, click) {
  const sx = e.clientX, sy = e.clientY;
  let moved = false;
  const mv = (ev) => {
    if (!moved && Math.hypot(ev.clientX - sx, ev.clientY - sy) < 3) return;
    if (!moved) { moved = true; host.dataset.dragging = "1"; document.body.classList.add("fa-dragging"); }
    move(ev, (ev.clientX - sx), (ev.clientY - sy));
  };
  const up = (ev) => {
    window.removeEventListener("pointermove", mv);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", up);
    if (!moved) { click?.(ev); return; }
    delete host.dataset.dragging;
    document.body.classList.remove("fa-dragging");
    factoryDragAt = Date.now();
    done(ev);
  };
  window.addEventListener("pointermove", mv);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", up);
}

/** Lines across the diagram where a box lines up with another. */
function guideLines(zoomEl, x, y) {
  for (const [cls, v, prop] of [["fa-snapline-v", x, "left"], ["fa-snapline-h", y, "top"]]) {
    let el = zoomEl.querySelector(`:scope > .${cls}`);
    if (v == null) { el?.remove(); continue; }
    if (!el) { el = document.createElement("div"); el.className = `fa-snapline ${cls}`; zoomEl.appendChild(el); }
    el.style[prop] = `${v}px`;
  }
}

/** Snap one coordinate: to another box's start, middle or end within the
 *  snapping distance (that line shown), else to the grid. */
function snapAxis(pos, size, lines, tol) {
  let best = null;
  for (const a of lines) for (const off of [0, size / 2, size]) {
    const d = a - (pos + off);
    if (Math.abs(d) <= tol && (best == null || Math.abs(d) < Math.abs(best.d))) best = { d, at: a };
  }
  return best ? { pos: pos + best.d, guide: best.at } : { pos: Math.round(pos / GRID) * GRID, guide: null };
}

function dragBox(S, e, host, zoomEl, node) {
  e.preventDefault();
  const z = Number(zoomEl.dataset.zoom) || 1;
  const x0 = parseFloat(node.style.left) || 0, y0 = parseFloat(node.style.top) || 0, w = node.offsetWidth, h = node.offsetHeight;
  const others = [...zoomEl.querySelectorAll(":scope > .tk-node")].filter((n) => n !== node)
    .map((n) => ({ x: parseFloat(n.style.left) || 0, y: parseFloat(n.style.top) || 0, w: n.offsetWidth, h: n.offsetHeight }));
  const xs = others.flatMap((o) => [o.x, o.x + o.w / 2, o.x + o.w]), ys = others.flatMap((o) => [o.y, o.y + o.h / 2, o.y + o.h]);
  const plan = factoryPlan(S);
  follow(e, host, (ev, dx, dy) => {
    let x = x0 + dx / z, y = y0 + dy / z, gx = null, gy = null;
    // ⌥ (Alt): no snapping.
    if (!ev.altKey) {
      ({ pos: x, guide: gx } = snapAxis(x, w, xs, SNAP_PX / z));
      ({ pos: y, guide: gy } = snapAxis(y, h, ys, SNAP_PX / z));
    }
    x = Math.max(0, x); y = Math.max(0, y);
    node.classList.add("fa-moving");
    Object.assign(node.style, { left: `${x}px`, top: `${y}px` });
    fitFree(zoomEl, true);
    guideLines(zoomEl, gx, gy);
    drawFactoryEdges(zoomEl, S, plan);
    drawRulers(host, S, { x, y, w, h });
  }, () => {
    node.classList.remove("fa-moving");
    guideLines(zoomEl, null, null);
    // Every box where it is now, so the others don't move if the columns change.
    const nodes = {};
    for (const n of zoomEl.querySelectorAll(":scope > .tk-node[data-step]")) nodes[n.dataset.step] = { x: Math.round(parseFloat(n.style.left) || 0), y: Math.round(parseFloat(n.style.top) || 0) };
    fitFree(zoomEl);
    applyZoom(host, S);
    saveLayout(S, { ...(layoutOf(S) ?? {}), v: 1, nodes });
  });
}

/** Move where a line meets a box: along the box's edges, to the side nearest the pointer. */
function dragEnd(S, e, host, zoomEl, dot) {
  e.preventDefault();
  e.stopPropagation();
  const key = dot.dataset.edge, end = dot.dataset.end;
  const id = key.split(">")[end === "from" ? 0 : 1];
  const el = zoomEl.querySelector(`.tk-node[data-step="${CSS.escape(id)}"]`);
  if (!el) return;
  const b = boxIn(zoomEl, el);
  const z = Number(zoomEl.dataset.zoom) || 1, zr = zoomEl.getBoundingClientRect();
  const f = factoryById(S.factory.id);
  const L = structuredClone(layoutOf(S) ?? {});
  L.v = 1;
  L.ends ??= {};
  const plan = factoryPlan(S);
  follow(e, host, (ev) => {
    const px = (ev.clientX - zr.left) / z, py = (ev.clientY - zr.top) / z;
    const cx = Math.min(b.x + b.w, Math.max(b.x, px)), cy = Math.min(b.y + b.h, Math.max(b.y, py));
    const sides = [["l", Math.hypot(px - b.x, py - cy)], ["r", Math.hypot(px - b.x - b.w, py - cy)], ["t", Math.hypot(px - cx, py - b.y)], ["b", Math.hypot(px - cx, py - b.y - b.h)]];
    const side = sides.sort((p, q) => p[1] - q[1])[0][0];
    let t = side === "l" || side === "r" ? (cy - b.y) / b.h : (cx - b.x) / b.w;
    if (!ev.altKey && Math.abs(t - 0.5) < 0.08) t = 0.5; // the middle catches it
    L.ends[key] = { from: END_FROM, to: END_TO, ...L.ends[key], [end]: { side, t: Math.round(t * 1000) / 1000 } };
    if (f) f.layout = L;
    drawFactoryEdges(zoomEl, S, plan);
  }, () => saveLayout(S, L));
}

/** Unlocked: rulers along the top and left of the view, in the diagram's
 *  units; `span` (a box being dragged) is marked on them. */
function drawRulers(host, S, span = null) {
  if (!S.factory.unlocked) return;
  const zoomEl = host.querySelector(".fa-zoom");
  if (!zoomEl) return;
  const z = Number(zoomEl.dataset.zoom) || 1, zr = zoomEl.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const step = [5, 10, 20, 25, 50, 100, 200, 500].find((s) => s * z >= 6) ?? 500;
  const every = [50, 100, 200, 500, 1000, 2000].find((s) => s * z >= 48) ?? 2000;
  for (const c of host.querySelectorAll(".fa-ruler")) {
    const across = c.classList.contains("fa-ruler-x");
    const cr = c.getBoundingClientRect();
    if (!cr.width || !cr.height) continue;
    c.width = Math.round(cr.width * dpr);
    c.height = Math.round(cr.height * dpr);
    const ctx = c.getContext("2d");
    ctx.scale(dpr, dpr);
    const cs = getComputedStyle(c);
    const len = across ? cr.width : cr.height, thick = across ? cr.height : cr.width;
    const origin = across ? zr.left - cr.left : zr.top - cr.top;
    if (span) {
      ctx.fillStyle = cs.outlineColor;
      ctx.globalAlpha = 0.22;
      const a = origin + (across ? span.x : span.y) * z, l = (across ? span.w : span.h) * z;
      across ? ctx.fillRect(a, 0, l, thick) : ctx.fillRect(0, a, thick, l);
      ctx.globalAlpha = 1;
    }
    ctx.strokeStyle = ctx.fillStyle = cs.color;
    ctx.lineWidth = 1;
    ctx.font = `9px ${cs.fontFamily}`;
    ctx.beginPath();
    for (let u = Math.floor(-origin / z / step) * step; origin + u * z <= len; u += step) {
      const p = Math.round(origin + u * z) + 0.5;
      const big = u % every === 0, mid = u % (step * 5) === 0;
      const tl = big ? thick - 3 : mid ? 6 : 3;
      if (across) { ctx.moveTo(p, thick); ctx.lineTo(p, thick - tl); } else { ctx.moveTo(thick, p); ctx.lineTo(thick - tl, p); }
      if (!big || u < 0) continue;
      if (across) ctx.fillText(String(u), p + 3, 9);
      else { ctx.save(); ctx.translate(9, p - 3); ctx.rotate(-Math.PI / 2); ctx.fillText(String(u), 0, 0); ctx.restore(); }
    }
    ctx.stroke();
  }
}

/** The nodes a loop runs again: back_to, the looping node, and every node on a path between them. */
function loopRegion(nodes, backTo, node) {
  if (backTo === node) return [node];
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const ancestors = (id) => {
    const seen = new Set(), todo = [...(byId.get(id)?.needs ?? [])];
    while (todo.length) { const x = todo.pop(); if (!seen.has(x)) { seen.add(x); todo.push(...(byId.get(x)?.needs ?? [])); } }
    return seen;
  };
  const up = ancestors(node);
  return nodes.filter((n) => n.id === backTo || n.id === node || (up.has(n.id) && ancestors(n.id).has(backTo))).map((n) => n.id);
}

/** "a and b", "a" or "b" (either may be empty). */
const bothText = (a, b) => (a && b ? tx("{a} and {b}", { a, b }) : a || b || "");
const untilText = (u) => bothText(u?.matches && tx("matches “{text}”", { text: u.matches }), u?.not_matches && tx("doesn't match “{text}”", { text: u.not_matches }));

/** The lines between nodes, and for a factory that repeats, a line from its
 *  last nodes back under the graph to its first ones. */
function drawFactoryEdges(g, S, plan = factoryPlan(S)) {
  if (!plan) return;
  const loops = plan.def.nodes.filter((n) => n.loop);
  const L = layoutOf(S) ?? {};
  // Room under the graph for the loop lines (before the lines' canvas takes its size).
  g.style.paddingBottom = loops.length || repeats(plan.def) ? `${40 + loops.length * 22}px` : "";
  let handles = drawLinks(g, S, plan) ?? "";
  const done = () => { coverLines(g); writeHandles(g, S, handles); };
  if (!loops.length && !repeats(plan.def)) return done();
  const svg = g.querySelector(".tk-edges");
  const box = g.getBoundingClientRect();
  const z = Number(g.dataset.zoom) || 1; // measured on screen, drawn unscaled
  const at = (id) => g.querySelector(`.tk-node[data-step="${CSS.escape(id)}"]`)?.getBoundingClientRect();
  const cx = (r) => (r.left + r.width / 2 - box.left) / z + g.scrollLeft;
  const bot = (r) => (r.bottom - box.top) / z + g.scrollTop;
  const lowest = Math.max(...plan.def.nodes.map((n) => at(n.id)).filter(Boolean).map(bot));
  const head = (p, q, cls) => {
    // An arrowhead at q, pointing the way from p.
    const l = Math.hypot(q.x - p.x, q.y - p.y) || 1, ux = (q.x - p.x) / l, uy = (q.y - p.y) / l;
    return `<path class="fa-loop-head${cls}" d="M${q.x - ux * 7 - uy * 4},${q.y - uy * 7 + ux * 4} L${q.x},${q.y} L${q.x - ux * 7 + uy * 4},${q.y - uy * 7 - ux * 4}"/>`;
  };
  // Each loop: from the looping node down, back under the graph, up into
  // back_to (one lane each), or through the elbows you gave it.
  let lane = 0;
  for (const n of loops) {
    const from = at(n.id), to = at(n.loop.back_to);
    if (!from || !to) continue;
    const y = lowest + 20 + lane++ * 22;
    const x2 = n.loop.back_to === n.id ? cx(to) - 26 : cx(to);
    const xa = n.loop.back_to === n.id ? cx(from) + 26 : cx(from);
    const key = `loop:${n.id}`;
    const pts = [{ x: xa, y: bot(from) }, ...(bendsOf(S, key) ?? [{ x: xa, y }, { x: x2, y }]), { x: x2, y: bot(to) + 4 }];
    const d = polyPath(pts);
    const st = plan.run?.nodes.find((x) => x.id === n.id);
    const max = Math.min(Math.max(n.loop.max ?? 3, 1), 20);
    const live = (st?.round ?? 1) > 1 && plan.run?.state === "running" ? " live" : "";
    const u = n.loop.until;
    const cond = u ? (u.matches != null ? tx("until {text}", { text: u.matches }) : tx("until not {text}", { text: u.not_matches ?? "" })) : tx("until you approve");
    const label = `${cond} · ${tx("max {n}", { n: max })}${plan.run ? ` · ${tx("round {n}", { n: Math.max(st?.round ?? 1, 1) })}` : ""}`;
    // The label over its longest stretch.
    let li = 0, ll = -1;
    for (let i = 0; i < pts.length - 1; i++) { const l = Math.hypot(pts[i + 1].x - pts[i].x, pts[i + 1].y - pts[i].y); if (l > ll) { ll = l; li = i; } }
    const mid = { x: (pts[li].x + pts[li + 1].x) / 2, y: (pts[li].y + pts[li + 1].y) / 2 };
    const picked = S.factory.unlocked && S.factory.selLine === key ? " sel" : "";
    svg.insertAdjacentHTML("beforeend", `<path class="fa-loop-line fa-back${live}${picked}" d="${d}"/>${head(pts.at(-2), pts.at(-1), " fa-back")}<text class="fa-loop-label" x="${mid.x}" y="${mid.y - 4}" text-anchor="middle">${esc(label.length > 60 ? label.slice(0, 59) + "…" : label)}</text>`);
    if (S.factory.unlocked) handles += lineHandles(key, d, pts, S);
  }
  if (!repeats(plan.def)) return done();
  const needed = new Set(plan.steps.flatMap((s) => s.needs));
  const ends = plan.steps.filter((s) => !needed.has(s.id)).map((s) => at(s.id)).filter(Boolean);
  const starts = plan.steps.filter((s) => !s.needs.length).map((s) => at(s.id)).filter(Boolean);
  if (!ends.length || !starts.length) return done();
  const x = (r) => (r.left + r.width / 2 - box.left) / z + g.scrollLeft;
  const bottom = (r) => (r.bottom - box.top) / z + g.scrollTop;
  // Below every node and loop, or where you dragged its lane.
  const y = Number.isFinite(L.repeat_y) ? L.repeat_y : Math.max(...[...ends, ...starts].map(bottom)) + 22 + lane * 22;
  const r = 10;
  let d = "";
  // Down from each last node, along the bottom, up into each first node.
  for (const e of ends) d += `M${x(e)},${bottom(e)} V${y - r} Q${x(e)},${y} ${x(e) - r},${y} `;
  const left = Math.min(...starts.map(x)), right = Math.max(...ends.map(x));
  d += `M${right - r},${y} H${left + r} `;
  for (const st of starts) d += `M${x(st) + r},${y} Q${x(st)},${y} ${x(st)},${y - r} V${bottom(st) + 6} `;
  const arrows = starts.map((st) => `<path class="fa-loop-head" d="M${x(st) - 4},${bottom(st) + 11} L${x(st)},${bottom(st) + 4} L${x(st) + 4},${bottom(st) + 11}"/>`).join("");
  const o = typeof plan.def.repeat === "object" ? plan.def.repeat : {};
  const label = o.after ? tx("repeat after {after}", { after: o.after }) : tx("repeat");
  const live = plan.run?.state === "running" ? " live" : "";
  const picked = S.factory.unlocked && S.factory.selLine === "repeat" ? " sel" : "";
  svg.insertAdjacentHTML("beforeend", `<path class="fa-loop-line${live}${picked}" d="${d}"/>${arrows}<text class="fa-loop-label" x="${(left + right) / 2}" y="${y - 5}" text-anchor="middle">${esc(label)}</text>`);
  if (S.factory.unlocked) handles += `<path class="fa-hit${S.factory.selLine === "repeat" ? " sel" : ""}" d="M${Math.min(left, right) - r},${y} H${Math.max(left, right) + r}" data-line="repeat" data-lane="${y}"><title>${esc(tx("Drag the line up or down"))}</title></path>`;
  done();
}

/** A factory's run on the time line: each node's span, tokens and state. */
function factoryTimelineHtml(S) {
  const plan = factoryPlan(S);
  const run = plan?.run ?? null;
  const now = Date.now();
  const level = plan ? stepLevels(plan.steps) : new Map();
  const rows = (plan?.steps ?? []).map((st) => {
    const r = run?.nodes.find((n) => n.id === st.id);
    const spans = (r?.rounds ?? []).filter((x) => x.started_at).map((x) => ({ at: x.started_at, end: x.ended_at ?? x.started_at, view: x.state }));
    if (r?.started_at) spans.push({ at: r.started_at, end: r.ended_at ?? (st.state === "running" || st.state === "needs" || st.state === "checking" ? null : r.started_at), view: st.state });
    return {
      id: st.id, name: st.title, agent: stepModelName(st), level: level.get(st.id) ?? 0, view: st.state, spans,
      tokens: { known: !!(r?.input_tokens || r?.output_tokens), input: r?.input_tokens ?? 0, output: r?.output_tokens ?? 0 },
    };
  });
  const tokIn = rows.reduce((n, r) => n + r.tokens.input, 0), tokOut = rows.reduce((n, r) => n + r.tokens.output, 0);
  const done = run ? run.nodes.filter((n) => n.state === "done" || n.state === "skipped").length : 0;
  const elapsed = run ? (run.ended_at ?? now) - run.started_at : 0;
  const side = `<aside class="tl-side">
      <div class="tl-k">${tx("Tokens")}</div>
      <div class="tl-big">${fmtCount(tokIn + tokOut)} <span class="tl-of">${tx("tokens")}</span></div>
      <div class="tl-sub">${tokIn || tokOut ? esc(tx("{in} in · {out} out", { in: fmtCount(tokIn), out: fmtCount(tokOut) })) : tx("No tokens yet.")}</div>
      <div class="tl-grid2">
        <div><div class="tl-k">${tx("Elapsed")}</div><div class="tl-v">${elapsed ? esc(fmtElapsed(elapsed)) : "–"}</div></div>
        <div><div class="tl-k">${tx("Nodes")}</div><div class="tl-v">${tx("{done} of {total}", { done, total: rows.length })}</div></div>
        <div><div class="tl-k">${tx("Started by")}</div><div class="tl-v">${esc(run?.trigger ?? "–")}</div></div>
        <div><div class="tl-k">${tx("Started")}</div><div class="tl-v">${run ? esc(fmtWhen(run.started_at)) : "–"}</div></div>
      </div>
      <div class="tl-k">${tx("Outcome")}</div>
      <div class="tk-state st-${esc(run?.state ?? "draft")}">${esc(run ? RUN_STATE_TEXT[run.state] ?? run.state : tx("not run yet"))}</div>
    </aside>`;
  return timelineCore({
    rows, selected: S.factory.selected, side, label: tx("node"), legend: [["checking", tx("checking")]], again: tx("rounds"),
    empty: run ? tx("This run hasn't started any node yet.") : tx("Nothing has run yet. Each node shows here as it runs, on one time line."),
    foot: (total) => {
      const failed = run?.nodes.filter((n) => n.state === "failed").length ?? 0;
      const head = run?.state === "done" ? tx("Done in {time}", { time: fmtElapsed(total) }) : `${RUN_STATE_TEXT[run?.state] ?? tx("Not run")} · ${fmtElapsed(total)}`;
      return failed ? tx("{head}: {done} of {total} nodes, {failed} failed.", { head, done, total: rows.length, failed })
        : tx("{head}: {done} of {total} nodes.", { head, done, total: rows.length });
    },
  });
}

function runProgress(run) {
  const done = run.nodes.filter((n) => n.state === "done" || n.state === "skipped").length;
  const needs = run.nodes.filter((n) => n.state === "needs").length;
  return needs ? tx("{done}/{total} nodes · {needs} waiting for you", { done, total: run.nodes.length, needs }) : tx("{done}/{total} nodes", { done, total: run.nodes.length });
}

function fmtWhen(ms) {
  const d = new Date(ms);
  const today = new Date().toDateString() === d.toDateString();
  return today ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : d.toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

const chips = (list) => list.map((x) => `<span class="fa-chip">${esc(x)}</span>`).join("");

function factorySideHtml(S, plan, f) {
  // A selected line (unlocked): its own panel.
  if (S.factory.unlocked && S.factory.selLine) return lineSideHtml(S, plan);
  const { def, run } = plan;
  const node = def.nodes.find((n) => n.id === S.factory.selected);
  if (!node) return factorySummaryHtml(S, plan, f);
  // Its harness being edited: as the file has it, not as the run shown had.
  if (S.factory.harness?.node === node.id && !inCluster(S.factory.id) && onSubstrate(S.factory.id)) {
    const now = f?.factory?.nodes.find((n) => n.id === node.id);
    if (now && (!now.wait || waitOf(now)?.kind === "command")) return harnessEditHtml(S, f.factory, now);
  }
  const r = run?.nodes.find((x) => x.id === node.id);
  const st = plan.steps.find((s) => s.id === node.id);
  const v = r?.state ?? "waiting";
  const parts = [`<div class="tk-side-title">${esc(st.title)}</div>`];
  const time = stepTime(st);
  parts.push(`<div class="tk-dim"><span class="tk-dot v-${esc(v)}"></span>${node.wait ? tx("wait node") : esc(stepModelName(st))} · ${esc(STEP_STATE_TEXT[v] ?? v)}${time && v !== "waiting" ? ` · ${esc(time)}` : ""}${!node.wait && node.edits === false ? ` · ${tx("reads only")}` : ""}</div>`);
  if (node.description?.trim()) parts.push(`<div class="fa-desc">${esc(node.description.trim())}</div>`);
  // What it waits for from you comes first.
  if (r?.question) parts.push(questionHtml(S, run, r));
  if (r?.gate) parts.push(gateHtml(S, run, r, node));
  // How it's wired.
  const title = (id) => def.nodes.find((n) => n.id === id)?.title?.trim() || id;
  if (node.needs?.length) {
    parts.push(`<label class="tk-lbl">${node.join === "any" ? tx("Goes on when the first of these is done") : tx("Gets the results of")}</label><div>${node.needs.map((n) => esc(title(n))).join(", ")}</div>`);
  }
  if (node.when) {
    const w = node.when;
    const cond = bothText(w.matches && tx("matches <code>{text}</code>", { text: esc(w.matches) }), w.not_matches && tx("doesn't match <code>{text}</code>", { text: esc(w.not_matches) }));
    parts.push(`<label class="tk-lbl">${tx("Runs only when")}</label><div>${tx("{node}'s answer {cond}", { node: esc(title(w.from)), cond })}</div>`);
  }
  if (node.loop) {
    const max = Math.min(Math.max(node.loop.max ?? 3, 1), 20);
    const until = node.loop.until ? tx("until its answer {cond}", { cond: esc(untilText(node.loop.until)) }) : tx("each time you reject its answer");
    const lv = { node: esc(title(node.loop.back_to)), until, rounds: max === 1 ? tx("{n} round", { n: max }) : tx("{n} rounds", { n: max }) };
    const loopText = node.loop.on_max === "continue" ? tx("Back to {node} {until}, at most {rounds}; then it goes on anyway.", lv) : tx("Back to {node} {until}, at most {rounds}; then it fails.", lv);
    parts.push(`<label class="tk-lbl">${tx("Loops")}</label><div>${loopText}${r ? ` <span class="tk-dim">${tx("Round {n} of {max}.", { n: Math.max(r.round ?? 1, 1), max })}</span>` : ""}</div>`);
  }
  if (node.approve) parts.push(`<label class="tk-lbl">${tx("Approval")}</label><div>${node.loop ? tx("When it's done, its answer waits for you: approve it (you can edit it first) or reject it for another round.") : tx("When it's done, its answer waits for you: approve it (you can edit it first) or reject it, which stops the run.")}</div>`);
  if (r?.feedback) {
    // "Rejected by you" is how the background process words a rejection (not shown text of ours).
    const sentBack = r.feedback.text.startsWith("Rejected by you") ? tx("Sent back by you in round {n}", { n: r.feedback.round })
      : tx("Sent back by {node} in round {n}", { node: esc(title(r.feedback.from)), n: r.feedback.round });
    parts.push(`<details class="tk-fold" open><summary>${sentBack}</summary><div class="tk-md">${renderMarkdown(clipEnd(r.feedback.text, 4000))}</div></details>`);
  }
  const wait = waitOf(node);
  const givesUp = node.timeout ? `<div class="tk-dim">${tx("Gives up after {timeout}.", { timeout: esc(node.timeout) })}</div>` : "";
  if (wait?.kind === "command") {
    const every = esc(node.every || "30s");
    const checks = node.timeout ? tx("Checks every {every}, gives up after {timeout}", { every, timeout: esc(node.timeout) }) : tx("Checks every {every}", { every });
    parts.push(`<label class="tk-lbl">${tx("Waits until this succeeds")}</label><div class="tk-pre">${esc(wait.text)}</div><div class="tk-dim">${checks}${r?.checks ? ` · ${(r.checks === 1 ? tx("checked {n} time", { n: r.checks }) : tx("checked {n} times", { n: r.checks }))}` : ""}</div>`);
    if (onSubstrate(S.factory.id)) parts.push(clusterSandboxHtml(run, node), harnessHtml(S, def, node));
  } else if (wait?.kind === "approval") {
    parts.push(`<label class="tk-lbl">${tx("Waits for your approval")}</label><div>${wait.text.trim() ? esc(wait.text) : `<span class="tk-dim">${tx("Approve to go on, or reject to stop the run.")}</span>`}</div>${givesUp}`);
  } else if (wait?.kind === "file") {
    parts.push(`<label class="tk-lbl">${tx("Waits until this changes")}</label><div class="tk-pre">${esc(wait.text)}</div>`
      + `<div class="tk-dim">${tx("A file, or anything in a folder (relative to the run's folder). Only a change after it began to wait counts.")}</div>${givesUp}`);
  } else if (wait?.kind === "at") {
    parts.push(`<label class="tk-lbl">${tx("Waits until")}</label><div>${esc(wait.text)}</div>${givesUp}`);
  } else if (wait?.kind === "webhook") {
    const url = onSubstrate(S.factory.id) ? `${CLUSTER_HOOKS}/factories/${plainId(runsAs(S.factory.id))}/signal/${node.id}`
      : `http://127.0.0.1:${factoryState.triggers.port ?? 4747}/factories/${f?.id ?? S.factory.id}/signal/${node.id}`;
    const secret = typeof node.wait.webhook === "string";
    parts.push(`<label class="tk-lbl">${tx("Waits for a signal")}</label><div class="fa-hook"><div class="tk-dim">${tx("POST to")}</div><div class="tk-pre">${esc(url)}</div>`
      + `<div class="tk-dim">${tx("for example")}</div><div class="tk-pre">curl -X POST${secret ? ` -H "X-Paw-Token: &lt;secret&gt;"` : ""} -d @alert.json ${esc(url)}</div>`
      + `<div class="tk-dim">${tx("The body becomes this node's answer. Every run waiting here goes on (?run=<id> picks one); a signal while no run waits here, or again after it went on, is ignored.")}</div></div>${givesUp}`);
  } else {
    const what = [
      node.skills && `<label class="tk-lbl">${tx("Skills")}</label><div>${node.skills.length ? chips(node.skills) : `<span class="tk-dim">${tx("none")}</span>`}</div>`,
      node.tools && `<label class="tk-lbl">${tx("Tools")}</label><div>${node.tools.length ? chips(node.tools) : `<span class="tk-dim">${tx("no built-in tools")}</span>`}</div>`,
      node.mcp && `<label class="tk-lbl">${tx("MCP servers")}</label><div>${node.mcp.length ? chips(node.mcp) : `<span class="tk-dim">${tx("none")}</span>`}</div>`,
    ].filter(Boolean);
    parts.push(what.length ? what.join("") : `<div class="tk-dim">${onSubstrate(S.factory.id) ? tx("Paw Agent's built-in tools. Your own skills and MCP servers aren't in the cluster.") : tx("All your skills, tools and MCP servers.")}</div>`);
    if (onSubstrate(S.factory.id)) parts.push(clusterSandboxHtml(run, node), harnessHtml(S, def, node));
    else if (node.sandbox) {
      const p = nodePolicy(def, node);
      parts.push(`<label class="tk-lbl">${tx("Its own sandbox")}</label><div>${p.enabled ? esc(sandboxSummary(p)) : tx("No sandbox")}</div>`);
    }
    if (node.timeout) parts.push(`<div class="tk-dim">${tx("Gives up after {timeout}", { timeout: esc(node.timeout) })}</div>`);
  }
  // The run's side of it.
  if (r?.state === "needs" && r.approval) {
    const a = r.approval;
    parts.push(`<div class="fa-ask"><div><b>${tx("Waiting for your approval")}</b></div><div>${esc(a.label || a.tool || tx("A tool call"))}</div>${a.detail ? `<div class="tk-pre">${esc(String(a.detail).slice(0, 1200))}</div>` : ""}${a.why ? `<div class="tk-dim">${esc(a.why)}</div>` : ""}
      <div class="tk-row"><button class="tk-btn primary" data-fact="approve" data-decision="once">${tx("Allow")}</button>${a.rule && !a.broad ? `<button class="tk-btn" data-fact="approve" data-decision="always" title="${esc(a.rule)}">${tx("Always allow")}</button>` : ""}<button class="tk-btn danger" data-fact="approve" data-decision="deny">${tx("Deny")}</button></div></div>`);
  }
  const btns = [
    run && ["failed", "stopped"].includes(v) && `<button class="tk-btn primary" data-fact="retry">${tx("Retry")}</button>`,
    run && !node.wait && r?.started_at && `<button class="tk-btn" data-fact="session" title="${esc(r.state === "running" || r.state === "needs" ? tx("Its conversation in a tab: live, and you can answer it there") : tx("Its conversation in a tab"))}">${tx("Open session")}</button>`,
    run && ["failed", "stopped", "waiting"].includes(v) && run.state !== "done" && `<button class="tk-btn" data-fact="skip">${tx("Skip")}</button>`,
  ].filter(Boolean);
  if (btns.length) parts.push(`<div class="tk-row">${btns.join("")}</div>`);
  if (r?.note) parts.push(`<div class="tk-dim">${esc(r.note)}</div>`);
  if (r?.error) parts.push(`<label class="tk-lbl">${tx("What went wrong")}</label><div class="tk-err">${esc(r.error)}</div>`);
  if (r?.result && r.state === "done" && !r.gate) parts.push(`<label class="tk-lbl">${node.wait ? tx("Output") : tx("Result")}</label><div class="tk-md">${renderMarkdown(clipEnd(r.result, 6000))}</div>`);
  if (r?.log?.length && (r.state !== "done" || r.gate)) {
    parts.push(`<label class="tk-lbl">${tx("Activity")}</label><div class="fa-log">${r.log.slice(-40).map((l) =>
      `<div class="fa-log-${esc(l.kind)}">${l.kind === "tool" ? "→ " : l.kind === "ask" ? "? " : l.kind === "you" ? esc(tx("you: ")) : ""}${esc(l.text)}</div>`).join("")}</div>`);
  }
  if (r?.input_tokens || r?.output_tokens) parts.push(`<div class="tk-dim">${esc(tx("↑ {in} ↓ {out} tokens", { in: fmtTokens(r.input_tokens ?? 0), out: fmtTokens(r.output_tokens ?? 0) }))}</div>`);
  if (!node.wait) parts.push(`<details class="tk-fold"${run ? "" : " open"}><summary>${tx("Prompt")}</summary><div class="tk-pre">${esc(node.prompt ?? "")}</div></details>`);
  return parts.join("");
}

// A run's sandboxes and what it made come only when asked for that run: asked
// again as its nodes change, and every few seconds while it's going (falling
// asleep is no event).
const CLUSTER_LOOK_MS = 4000;
const clusterLooks = new Map(); // run id -> { at, sig, sandboxes, result, busy }
function clusterDetails(run) {
  if (!run) return {};
  const sig = run.state + run.nodes.map((n) => `${n.state}${n.round ?? 0}${n.question ? "?" : ""}`).join();
  const d = clusterLooks.get(run.id) ?? { at: 0, sig: "", sandboxes: null, result: null, busy: false };
  clusterLooks.set(run.id, d);
  const settling = run.state === "running" || (!d.result && Date.now() - (run.ended_at ?? 0) < 60000);
  if (!d.busy && (sig !== d.sig || (settling && Date.now() - d.at > CLUSTER_LOOK_MS))) {
    d.busy = true;
    d.sig = sig;
    invoke("factory_get", { run: run.id }).then((r) => {
      const was = JSON.stringify([d.sandboxes, d.result]);
      d.sandboxes = r?.sandboxes ?? null;
      d.result = r?.result ?? null;
      d.at = Date.now();
      d.busy = false;
      if (JSON.stringify([d.sandboxes, d.result]) !== was) renderFactoryTabs();
    }).catch(() => { d.at = Date.now(); d.busy = false; });
  }
  return d;
}

/** A node's sandbox in the cluster: one of its own, new for each run. */
function clusterSandboxHtml(run, node) {
  const s = clusterDetails(run).sandboxes?.[node.id];
  const state = { working: tx("working"), asleep: tx("asleep"), gone: tx("deleted, its work is done"), crashed: tx("crashed"), new: tx("starting") }[s?.state];
  return `<label class="tk-lbl">${tx("Its own sandbox")}</label><div>${tx("A sandbox of its own in the cluster, new for each run. It sleeps while the node waits for you.")}</div>`
    + (s?.actor ? `<div class="tk-dim"><code>${esc(s.actor)}</code>${state ? ` · ${esc(state)}` : ""}</div>` : "");
}

/** What a node's sandbox on a cluster has: its harness over the factory's (Harness::over). */
function harnessHtml(S, def, node) {
  const base = { ...harnessOf(def.harness) }, own = harnessOf(node.harness) ?? {};
  if (HARNESS_TOOLS.some((k) => own[k] != null)) for (const k of HARNESS_TOOLS) delete base[k];
  const h = { ...base, ...own };
  const list = (label, items) => (items?.length ? `<div class="tk-dim">${label}</div><div>${chips(items)}</div>` : "");
  return `<label class="tk-lbl">${tx("Harness")}</label><div><code>${esc(toolsText(h))}</code></div>`
    + (h.setup?.trim() ? `<div class="tk-dim">${node.wait ? tx("Before its first check") : tx("Before the agent starts")}</div><div class="tk-pre">${esc(h.setup.trim())}</div>` : "")
    + list(tx("Hosts it may reach"), h.egress)
    + list(tx("Secrets"), h.secrets);
}

/** A draft you're typing for a node (an answer, an edit), kept across redraws. */
const draftKey = (run, r, k) => `${run.id}/${r.id}/${k}`;
const draftOf = (S, key, dflt = "") => (S.factory.drafts ??= {})[key] ?? dflt;

/** A node's agent asks you something (ask_user). */
function questionHtml(S, run, r) {
  const q = r.question;
  const choices = (q.choices ?? []).map((c, i) => `<button class="tk-btn" data-fact="answer" data-choice="${i}">${esc(c)}</button>`).join("");
  return `<div class="fa-ask"><div><b>${tx("{node} asks you", { node: esc(r.id) })}</b></div><div class="tk-md">${renderMarkdown(String(q.question ?? ""))}</div>
    ${choices ? `<div class="tk-row fa-choices">${choices}</div>` : ""}
    <textarea class="tk-in" rows="3" data-fact-in="${esc(draftKey(run, r, "answer"))}" placeholder="${esc(choices ? tx("Or write your answer…") : tx("Your answer…"))}">${esc(draftOf(S, draftKey(run, r, "answer")))}</textarea>
    <div class="tk-row"><button class="tk-btn primary" data-fact="answer">${tx("Send answer")}</button><span class="tk-dim">${tx("or answer in its session")}</span></div></div>`;
}

/** A node's answer waiting for your approval (approve: true). */
function gateHtml(S, run, r, node) {
  return `<div class="fa-ask fa-gate"><div><b>${tx("Its answer waits for your approval")}</b></div>
    <div class="tk-dim">${tx("Edit it if you like: the next nodes get it as you approve it.")}</div>
    <textarea class="tk-in fa-gate-text" rows="10" data-fact-in="${esc(draftKey(run, r, "gate"))}">${esc(draftOf(S, draftKey(run, r, "gate"), r.result ?? ""))}</textarea>
    <input class="tk-in" data-fact-in="${esc(draftKey(run, r, "why"))}" value="${esc(draftOf(S, draftKey(run, r, "why")))}" placeholder="${esc(node.loop ? tx("Why you reject it (goes back as feedback)") : tx("Why you reject it (the run stops)"))}">
    <div class="tk-row"><button class="tk-btn primary" data-fact="gate-approve">${tx("Approve")}</button><button class="tk-btn danger" data-fact="gate-reject">${node.loop ? tx("Reject") : tx("Reject and stop")}</button></div></div>`;
}

function factorySummaryHtml(S, plan, f) {
  const { def, run } = plan, there = onSubstrate(S.factory.id);
  const parts = [`<div class="tk-side-title">${esc(def.name)}</div>`];
  if (def.description?.trim()) parts.push(`<div class="tk-goal">${esc(def.description.trim())}</div>`);
  parts.push(`<div class="tk-dim"><code class="fa-id" title="${esc(tx("The factory's id (its file name)"))}">${esc(plainId(S.factory.id))}</code> · ${(def.nodes.length === 1 ? tx("{n} node", { n: 1 }) : tx("{n} nodes", { n: def.nodes.length }))} · ${tx("works in {folder}", { folder: esc(there ? def.project?.git || tx("the cluster") : def.folder?.trim() || "~") })}${def.model ? ` · ${esc(modelShort(def.model))}` : ""}</div>`);
  // Its nodes' sandbox: the file's section over Settings', or Settings' as it is.
  const sb = def.sandbox ? factorySandbox(def.sandbox) : settings.sandbox;
  parts.push(`<div class="tk-dim">${there ? tx("Each node works in a sandbox of its own, new for each run.") : sb?.enabled ? esc(sandboxSummary(sb)) : tx("No sandbox: its nodes run like a tab without one.")}</div>`);
  const own = def.nodes.filter((n) => n.sandbox).length;
  if (own && !there) parts.push(`<div class="tk-dim">${tx(own === 1 ? "{n} node has a sandbox setting of its own." : "{n} nodes have a sandbox setting of their own.", { n: own })}</div>`);
  // What runs outside it even so: wait nodes' and the watch trigger's commands.
  const waits = def.nodes.filter((n) => waitOf(n)?.kind === "command").length, watch = !!def.trigger?.watch;
  if (sb?.enabled && !there && (waits || watch)) {
    parts.push(`<div class="tk-dim fa-unboxed">${waits && watch ? tx("Its wait nodes' and its watch trigger's commands run without a sandbox.")
      : waits ? tx("Its wait nodes' commands run without a sandbox.") : tx("Its watch trigger's command runs without a sandbox.")}</div>`);
  }
  // The trigger as the file has it now (the run may be of an older version).
  parts.push(triggerHtml(S.factory.id, f?.factory ?? def));
  // On Substrate a run is of what was deployed, which has a few settings of the cluster's.
  const file = factoryState.copies.get(f?.deployed?.id)?.factory ?? f?.factory;
  if (run && file && JSON.stringify(file) !== JSON.stringify(run.def)) {
    parts.push(`<div class="tk-hint">${tx("The graph shows this run as it was when it started; the file has changed since.")}</div>`);
  } else if (!run && plan.latest) {
    parts.push(`<div class="tk-hint">${tx("The last run ({when}, {state}) used an earlier version of the file; pick it in the run list to see it.", { when: esc(fmtWhen(plan.latest.started_at)), state: esc(RUN_STATE_TEXT[plan.latest.state] ?? plan.latest.state) })}</div>`);
  }
  if (f?.error && run) parts.push(`<div class="tk-warn">${tx("The file has a problem now: {error}", { error: esc(f.error) })}</div>`);
  if (run) {
    parts.push(`<label class="tk-lbl">${tx("This run")}</label><div class="tk-dim">${tx("Started {when} ({trigger})", { when: esc(fmtWhen(run.started_at)), trigger: esc(run.trigger) })}${run.ended_at ? ` · ${tx("took {time}", { time: esc(fmtElapsed(run.ended_at - run.started_at)) })}` : ""} · ${tx("works in {folder}", { folder: esc(runFolder(run)) })}</div>
      <div class="fa-exec"><span class="tk-dim">${tx("Execution")}</span><code title="${esc(tx("The run's execution id"))}">${esc(run.id)}</code>${there ? "" : `<button class="tk-btn" data-fact="rundir" title="${esc(tildify(runDir(run)))}">${tx("Open its folder")}</button>`}</div>`);
    // What its nodes made: a branch in the project's own repository, or the operator's copy.
    const made = there ? clusterDetails(run).result : null;
    if (made) parts.push(clusterResultHtml(made));
    if ((run.trigger === "manual" || run.trigger === "chat") && run.payload?.trim()) parts.push(`<label class="tk-lbl">${tx("Task")}</label><div class="tk-md">${renderMarkdown(clipEnd(run.payload.trim(), 2000))}</div>`);
    if (run.state === "done") {
      // The nodes nobody else needed: their answers are the run's outcome.
      const needed = new Set(def.nodes.flatMap((n) => n.needs ?? []));
      const ends = run.nodes.filter((n) => !needed.has(n.id) && n.state === "done");
      parts.push(`<label class="tk-lbl">${tx("Outcome")}</label>${ends.map((n) =>
        `<div class="tk-out"><div class="tk-dim">${esc(def.nodes.find((d) => d.id === n.id)?.title || n.id)}</div><div class="tk-md">${renderMarkdown(clipEnd(String(n.result ?? ""), 4000))}</div></div>`).join("")}`);
    }
  } else {
    parts.push(there ? `<div class="tk-hint">${tx("Click a node to see its task. Runs go in the cluster, also while Paw is closed. Nodes that don't need each other run side by side.")}</div>` : `<div class="tk-hint">${tx("Click a node to see its task. Run a task runs the factory in the background: it keeps going if you close the window. Nodes that don't need each other run side by side, as many as Settings › General › Agents at once allows; nodes that change files run one at a time.")}</div>`);
  }
  parts.push(`<div class="tk-dim fa-path">${esc(tildify(f?.path ?? ""))}</div>`);
  return parts.join("");
}

/** A finished run's work in the cluster: the branch and the files changed. */
function clusterResultHtml({ branch, files = [], pushed, note }) {
  const said = pushed ? tx("On the branch {branch}, pushed to the project.", { branch: `<code>${esc(branch)}</code>` })
    : files.length ? tx("On the branch {branch}, kept in the cluster.", { branch: `<code>${esc(branch ?? "")}</code>` }) : tx("No files changed.");
  return `<label class="tk-lbl">${tx("Files")}</label><div class="tk-dim">${said}</div>`
    + (files.length ? `<div class="tk-pre">${files.slice(0, 50).map(esc).join("\n")}${files.length > 50 ? "\n…" : ""}</div>` : "")
    + (note ? `<div class="tk-warn">${esc(note)}</div>` : "");
}

/** A factory's sandbox section over Settings' policy (as the background process applies it). */
const factorySandbox = (spec) => sandboxOver(settings.sandbox, spec);

/** A node's sandbox: its own section over its factory's, over Settings' (Factory::sandbox_for). */
function nodePolicy(def, node) {
  const base = def?.sandbox ? factorySandbox(def.sandbox) : settings.sandbox ?? {};
  return node?.sandbox ? sandboxOver(base, node.sandbox) : base;
}

/** A sandbox section over a policy (Spec::over). */
function sandboxOver(base, spec) {
  const p = structuredClone(base ?? {});
  p.enabled = spec.enabled !== false;
  if (spec.write) p.write = spec.write;
  if (spec.run) { p.any_program = false; p.programs = spec.run; }
  if (spec.network === true) p.network = "on";
  else if (spec.network === false) p.network = "off";
  else if (Array.isArray(spec.network)) { p.network = "listed"; p.network_programs = spec.network; }
  return p;
}

/** Clicks on a factory board (bindTaskView passes them here). */
async function factoryClick(S, e, P) {
  const node = e.target.closest(".tk-node");
  if (node) {
    if (Date.now() - factoryDragAt < 300) return; // the end of a drag, not a click
    S.factory.selected = S.factory.selected === node.dataset.step ? null : node.dataset.step;
    S.factory.selLine = null;
    S.factory.selBend = null;
    saveWorkspaceSoon();
    withPane(P, renderTaskView);
    return;
  }
  const b = e.target.closest("[data-fact]");
  if (!b || b.tagName === "SELECT") return;
  // Stop, Retry, Skip and approvals act on the run shown.
  const run = factoryPlan(S)?.run;
  if (inCluster(S.factory.id) && ["edit", "deploy", "substrate"].includes(b.dataset.fact)) return;
  if (onSubstrate(S.factory.id) && ["rundir", "par-up", "par-down"].includes(b.dataset.fact)) return;
  const fail = (err) => boardSay(S, { bad: true, text: `✗ ${err}` });
  try {
    switch (b.dataset.fact) {
      case "said": boardQuiet(S); break;
      case "run": await startFactoryRun(S, P, null, null); break;
      case "rundir": if (run) await invoke("open_folder", { path: runDir(run) }); break;
      case "par-up": case "par-down": {
        const f = factoryById(S.factory.id);
        const now = triggerOf(S.factory.id)?.parallel ?? f?.factory?.parallel ?? 1;
        const to = Math.max(1, Math.min(20, now + (b.dataset.fact === "par-up" ? 1 : -1)));
        if (to !== now) { await invoke("factory_set_parallel", { factory: S.factory.id, parallel: to }); await loadFactories(); }
        break;
      }
      case "zoom-in": case "zoom-out": setZoom(S, withPane(P, () => $("task-view")), b.dataset.fact.slice(5)); break;
      case "zoom-100": setZoom(S, withPane(P, () => $("task-view")), 1); break;
      case "zoom-fit": setZoom(S, withPane(P, () => $("task-view")), "fit"); break;
      case "line-add": editSelectedLine(S, "add"); break;
      case "line-remove": editSelectedLine(S, "remove"); break;
      case "line-straight": editSelectedLine(S, "straight"); break;
      case "lock":
        S.factory.unlocked = !S.factory.unlocked;
        S.factory.selLine = null;
        S.factory.selBend = null;
        saveWorkspaceSoon();
        withPane(P, renderTaskView);
        break;
      case "layout-reset":
        if (!await askSure(tx("Reset this diagram's layout? The boxes and lines go back to where Paw puts them."), { yes: tx("Reset") })) break;
        layoutHistory(S);
        await saveLayout(S, null);
        // ⌘Z undoes it (the question had the prompt take the keys).
        if (document.activeElement?.matches?.("textarea, input")) document.activeElement.blur();
        withPane(P, renderTaskView);
        break;
      case "answer": {
        const r = run?.nodes.find((n) => n.id === S.factory.selected);
        if (!r?.question) break;
        const key = draftKey(run, r, "answer");
        const text = b.dataset.choice != null ? r.question.choices?.[+b.dataset.choice] : draftOf(S, key).trim();
        if (!text) { b.closest(".fa-ask")?.querySelector("textarea")?.focus(); break; }
        await invoke("factory_answer", { run: run.id, node: r.id, text });
        delete S.factory.drafts[key];
        break;
      }
      case "gate-approve": case "gate-reject": {
        const r = run?.nodes.find((n) => n.id === S.factory.selected);
        if (!r?.gate) break;
        const approve = b.dataset.fact === "gate-approve";
        const text = approve ? draftOf(S, draftKey(run, r, "gate"), r.result ?? "") : draftOf(S, draftKey(run, r, "why"));
        await invoke("factory_decide", { run: run.id, node: r.id, approve, text: text || null });
        for (const k of ["gate", "why"]) delete S.factory.drafts?.[draftKey(run, r, k)];
        break;
      }
      case "session": if (run && S.factory.selected) await openNodeSession(S, run.id, S.factory.selected); break;
      case "stop": if (run?.state === "running") await invoke("factory_stop", { run: run.id }); break;
      case "substrate": substrateCopy(S, S.factory.id); break;
      case "deploy": deployFactory(S, S.factory.id, b.getBoundingClientRect()); break;
      case "pause": {
        const t = triggerOf(S.factory.id);
        if (t) { await invoke("factory_pause", { factory: runsAs(S.factory.id), paused: !t.paused }); await loadFactories(); }
        break;
      }
      case "retry": if (run) await invoke("factory_retry", { run: run.id, node: S.factory.selected }); break;
      case "skip": if (run) await invoke("factory_skip", { run: run.id, node: S.factory.selected }); break;
      case "edit": {
        const f = factoryById(S.factory.id);
        if (f) await editFactoryFile(S, f);
        break;
      }
      case "harness-base": {
        const ed = S.factory.harness, k = b.dataset.key;
        if (!ed) break;
        ed.own[k] = !b.checked;
        // Its own begins as the factory's, to change from there.
        if (ed.own[k] && !ed.text[k].trim()) ed.text[k] = harnessText(k, harnessOf(factoryById(S.factory.id)?.factory?.harness)?.[k]);
        // A box you typed in keeps the panel from being drawn again.
        document.activeElement?.blur?.();
        withPane(P, renderTaskView);
        toField(withPane(P, () => $("task-view"))?.querySelector(`[data-fact-in="harness.${k}"]`));
        break;
      }
      case "harness-save": case "harness-cancel":
        if (document.activeElement?.matches?.("textarea, input")) document.activeElement.blur();
        if (b.dataset.fact === "harness-save") await saveHarness(S);
        else S.factory.harness = null;
        // What's wrong stands above the buttons, at the end.
        if (S.factory.harness?.error) {
          withPane(P, renderTaskView);
          const side = withPane(P, () => $("task-view"))?.querySelector(".tk-side");
          if (side) side.scrollTop = side.scrollHeight;
        }
        break;
      case "approve": {
        const r = run?.nodes.find((n) => n.id === S.factory.selected);
        if (!r?.approval || r.agent == null) break;
        await invoke("paw_agent_approve", { id: r.agent, request: r.approval.request, decision: b.dataset.decision, rule: r.approval.rule ?? null });
        // Always: for this factory in this folder, for its other nodes and its next runs too.
        if (b.dataset.decision === "always" && r.approval.rule && !inCluster(run.factory)) await saveFactoryRule(run.factory, runFolderAbs(run), r.approval.rule, r.approval.label);
        break;
      }
    }
  } catch (err) {
    fail(err);
  }
  withPane(P, renderTaskView);
}

/** Start a run and show it, with its first node picked: its session is a
 *  click away (Open session), for a factory whose first node talks with you. */
async function startFactoryRun(S, P, folder, task) {
  const id = await invoke("factory_run", { factory: runsAs(S.factory.id), payload: task, folder, model: defaultPawModel() || null });
  S.factory.run = id; // show this run, even with others going
  const def = factoryById(S.factory.id)?.factory;
  S.factory.selected = def?.nodes.find((n) => !(n.needs ?? []).length)?.id ?? def?.nodes[0]?.id ?? null;
  saveWorkspaceSoon();
  await loadFactories();
  if (!factoryState.runs.has(id)) {
    const r = await invoke("factory_get", { run: id });
    if (r) factoryState.runs.set(id, r);
  }
  withPane(P, renderTaskView);
}

/** Typing an answer or an edit in the side panel (kept across redraws). */
function factoryInput(S, e) {
  const k = e.target.dataset?.factIn;
  if (k?.startsWith("harness.")) { if (S.factory.harness) S.factory.harness.text[k.slice(8)] = e.target.value; return; }
  if (k) (S.factory.drafts ??= {})[k] = e.target.value;
}

function factoryChange(S, e, P) {
  if (e.target.matches?.("select[data-fact-in='harness.tools']") && S.factory.harness) {
    S.factory.harness.text.tools = e.target.value;
    e.target.blur(); // a field with the cursor in it isn't drawn again
    withPane(P, renderTaskView);
    toField(withPane(P, () => $("task-view"))?.querySelector(".tk-side select ~ :is(input, textarea)[data-fact-in^='harness.']"));
    return true;
  }
  if (!e.target.matches?.("select[data-fact=pick]")) return false;
  S.factory.run = e.target.value || null;
  saveWorkspaceSoon();
  withPane(P, renderTaskView);
  return true;
}

// ---------- the run picker ----------
// Runs going report many times a second, and each report redraws the board.
// A redraw replaces the picker, and what you choose in the old one (open as a
// macOS menu) is lost: the view stayed on the run it showed. While the picker
// is open the board waits (the time limit in case closing it goes unseen).
const PICK_HOLD_MS = 20000;
const pickingRun = (host) => !!host.dataset.picking && Date.now() - Number(host.dataset.picking) < PICK_HOLD_MS;
function pickerHost(el) {
  const sel = el?.closest?.("select[data-fact=pick]");
  if (!sel) return null;
  for (const P of panes.values()) {
    const host = withPane(P, () => $("task-view"));
    if (host?.contains(sel)) return host;
  }
  return null;
}
document.addEventListener("pointerdown", (e) => {
  const host = pickerHost(e.target);
  // A click anywhere else ends any hold.
  for (const P of panes.values()) {
    const h = withPane(P, () => $("task-view"));
    if (h && h !== host && h.dataset.picking) { delete h.dataset.picking; withPane(P, renderTaskView); }
  }
  if (host) host.dataset.picking = String(Date.now());
}, true);
document.addEventListener("focusin", (e) => { const host = pickerHost(e.target); if (host) host.dataset.picking = String(Date.now()); });
for (const ev of ["change", "focusout"]) {
  document.addEventListener(ev, (e) => {
    const host = pickerHost(e.target);
    if (!host?.dataset.picking) return;
    delete host.dataset.picking;
    // Closed without a choice: catch up with what happened meanwhile.
    if (ev === "focusout") for (const P of panes.values()) if (withPane(P, () => $("task-view")) === host) withPane(P, renderTaskView);
  }, true);
}

// ---------- a node's session in a tab ----------
/** Open (or go to) a node's conversation in a tab: live while it runs (you can
 *  answer its questions there), its saved conversation once it's done. */
async function openNodeSession(F, runId, nodeId) {
  const open = [...sessions.values()].find((T) => T.nodeOf?.run === runId && T.nodeOf?.node === nodeId);
  if (open) { select(open.sid); return open; }
  const run = factoryState.runs.get(runId);
  const node = run?.def.nodes.find((n) => n.id === nodeId);
  if (!run || !node) return null;
  const T = await newSession("paw", { cwd: inCluster(run.factory) ? homeDir : runFolder(run), nodeOf: { factory: run.factory, run: runId, node: nodeId }, after: F });
  if (!T) return null;
  T.title = `${node.title?.trim() || nodeId} · ${run.def.name}`;
  await loadNodeSession(T);
  renderTabs();
  return T;
}

/** Fill a node's tab: attach to its agent while it works, else read its saved conversation. */
async function loadNodeSession(T) {
  const { run: runId, node: nodeId } = T.nodeOf;
  const run = factoryState.runs.get(runId) ?? await invoke("factory_get", { run: runId }).catch(() => null);
  const r = run?.nodes.find((n) => n.id === nodeId);
  const live = r && (r.state === "running" || r.state === "needs") && !r.gate && r.agent != null;
  if (live) {
    const att = await invoke("daemon_attach", { procs: [r.agent], shells: [], after: 0 }).catch(() => null);
    if (att?.procs?.[String(r.agent)]) {
      T.proc = r.agent;
      T.info = att.procs[String(r.agent)].info;
      procToSid.set(T.proc, T.sid);
      T.busy = !!att.procs[String(r.agent)].working;
      sys(T, tx("— {node} in run {run}: live. When it asks you something, type your answer here. —", { node: nodeId, run: shortRunId(runId) }));
      replayEvents(att.events ?? []);
      if (r.question) sys(T, `? ${r.question.question}`);
      refresh(T);
      return;
    }
  }
  const convs = await invoke("factory_conversation", { run: runId, node: nodeId }).catch((e) => { sys(T, `✗ ${e}`); return []; });
  const where = { node: nodeId, run: shortRunId(runId) };
  sys(T, r ? tx("— {node} in run {run} ({state}): its saved conversation; read only. —", { ...where, state: r.state === "needs" && r.gate ? tx("waiting for your approval") : STEP_STATE_TEXT[r.state] ?? r.state })
    : tx("— {node} in run {run}: its saved conversation; read only. —", where));
  convs.forEach((lines, i) => {
    if (convs.length > 1) sys(T, tx("— round {n} —", { n: i + 1 }));
    for (const text of lines) {
      if (text.startsWith('{"type":"paw","subtype":"compacted"')) {
        sys(T, tx("— The conversation got long, so Paw summarized its earlier part. The recent turns stay as they were; later requests send the summary instead of the whole history."));
        continue;
      }
      // The prompts it got show as yours do; the rest as the agent's events.
      const prompt = text.startsWith('{"type":"user"') && !text.includes('"tool_result"');
      pushLine(T, { stream: prompt ? "stdin" : "stdout", text, ts: Date.now() });
    }
  });
  if (!convs.length) sys(T, tx("Nothing saved for it yet."));
  refresh(T);
}

/** The run's state of the node a tab shows. */
const nodeRunOf = (T) => factoryState.runs.get(T.nodeOf.run)?.nodes.find((n) => n.id === T.nodeOf.node) ?? null;

function nodePlaceholder(T) {
  const r = nodeRunOf(T);
  if (r?.question) return tx("Answer its question… (⏎ sends it to the node)");
  if (r?.gate) return tx("Its answer waits for your approval in the factory's view");
  if (r?.state === "running" || r?.state === "needs") return tx("It's working: when it asks you something, answer here");
  return tx("Read only: this node has finished");
}

/** A prompt typed in a node's tab: the answer to its question, if it asks one. */
async function nodeSessionSend(T, text) {
  const run = factoryState.runs.get(T.nodeOf.run);
  const r = run?.nodes.find((n) => n.id === T.nodeOf.node);
  if (r?.question) {
    pushLine(T, { stream: "stdin", text, ts: Date.now() });
    try { await invoke("factory_answer", { run: run.id, node: r.id, text }); }
    catch (e) { sys(T, `✗ ${e}`); }
    return;
  }
  sys(T, r && (r.state === "running" || r.state === "needs")
    ? tx("It's working: you can write here when it asks you something (it shows in the factory's view too).")
    : tx("This node has finished: its session is read only. Retry it in the factory's view to run it again."));
}

// ---------- starting runs from a tab ----------
/** A note in a tab that a run started, with a link to it. */
function factoryRunNote(S, ev) {
  const started = tx("Started <b>{name}</b> in {folder} · run <code>{run}</code>", { name: esc(ev.name ?? ev.factory), folder: esc(tildify(ev.folder ?? "")), run: esc(shortRunId(ev.run)) });
  info(S, `<span class="fa-ico" aria-hidden="true"></span> ${started} · <a href="#" class="fa-open-run" data-factory="${esc(ev.factory)}" data-run="${esc(ev.run)}">${tx("Open run")}</a>`);
}

/** /factory run <name> [task]: a run in the tab's folder (or the factory's, from a home-folder tab). */
async function runFactoryFromTab(S, which, task) {
  await loadFactories();
  const want = which.toLowerCase();
  const f = factoryState.list.find((x) => x.id === which || x.id.toLowerCase() === want || x.factory?.name?.toLowerCase() === want);
  if (!f) { sys(S, tx("No factory “{name}”. /factories lists them.", { name: which })); return; }
  if (!f.factory) { sys(S, `✗ ${tx("{file} can't be read: {error}", { file: `${f.id}.yaml`, error: f.error })}`); return; }
  const folder = S.cwd && S.cwd !== homeDir ? S.cwd : null;
  try {
    const run = await invoke("factory_run", { factory: runsAs(f.id), payload: task || null, folder, model: defaultPawModel() || null });
    factoryRunNote(S, { factory: f.id, name: f.factory.name, run, folder: onSubstrate(f.id) ? tx("the cluster") : folder ?? (f.factory.folder?.trim() || "~") });
    loadFactories();
  } catch (e) { sys(S, `✗ ${e}`); }
}

document.addEventListener("click", async (e) => {
  const a = e.target.closest?.(".fa-open-run");
  if (!a) return;
  e.preventDefault();
  if (!factoryState.loaded) await loadFactories();
  const F = await openFactory(a.dataset.factory);
  if (F?.factory) { F.factory.run = a.dataset.run; F.factory.selected = null; saveWorkspaceSoon(); renderFactoryTabs(); }
});

// ---------- /factories ----------
async function factoriesListHtml() {
  await loadFactories();
  const list = factoryState.list;
  const dir = tildify(factoryState.dir);
  if (!list.length) return `<span class="dim">${tx("No factories yet. Make one with {cmd} (they live in {dir}).", { cmd: `<span class="cmd">/factory new &lt;name&gt;</span>`, dir: esc(dir) })}</span>`;
  const glyph = { running: "●", done: "✓", failed: "✗", stopped: "■" };
  const cls = { running: "ok", done: "ok", failed: "err", stopped: "warn" };
  const rows = list.map((f) => {
    const run = runsOf(f.id)[0];
    const name = f.factory?.name || f.id;
    const what = f.error ? `<span class="err">${tx("can't be read: {error}", { error: esc(f.error.length > 80 ? f.error.slice(0, 79) + "…" : f.error) })}</span>`
      : (f.factory.nodes.length === 1 ? tx("{n} node", { n: 1 }) : tx("{n} nodes", { n: f.factory.nodes.length })) +
        (run ? ` · ${tx("last run {when}", { when: esc(fmtWhen(run.started_at)) })} <span class="${cls[run.state] ?? "dim"}">${esc(RUN_STATE_TEXT[run.state] ?? run.state)}</span>` : ` · ${tx("never run")}`);
    return `<span class="${run ? cls[run.state] ?? "dim" : "dim"}">${run ? glyph[run.state] ?? "·" : "◇"}</span> ` +
      `<a href="#" class="task-link" data-open-factory="${esc(f.id)}" title="${esc(tx("Open this factory"))}">${esc(name)}</a>  ${what}${onSubstrate(f.id) ? ` <span class="dim">· Substrate${deployState(f.id) ? `, ${esc(DEPLOY_TEXT[deployState(f.id)])}` : ""}</span>` : ""}`;
  });
  return `<span class="help-h">${tx("Factories ({n})", { n: list.length })}</span> <span class="dim">${esc(dir)}</span>\n${rows.join("\n")}`;
}

document.addEventListener("click", (e) => {
  const a = e.target.closest?.("[data-open-factory]");
  if (!a) return;
  e.preventDefault();
  openFactory(a.dataset.openFactory);
});
