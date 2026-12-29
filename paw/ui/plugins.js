// Plugins: small JavaScript programs that extend the terminal (Settings ›
// Plugins installs them; the catalog is plugins/ in Paw's repository).
//
// Each runs in its own web worker, away from the window: it sees a `paw`
// object and nothing of Paw's own code. What it asks for goes through the
// host below, which checks the permissions its manifest declares (and the
// user approved when installing):
//   commands  — slash commands; printing in a tab
//   statusbar — a short text in the status bar
//   events    — prompts sent, agent turns (time, tokens), shell commands
//   prompt    — put text in the prompt, or send it to the tab's agent
//   shell     — run a command in the tab's shell (shown there like typed)
//   network   — paw.http (Paw makes the request: only to hosts the user
//               approved, with secrets the plugin never sees) and fetch
//               (without it they're taken away)
//   tasks     — read the tasks' plans, and hear when they change
//   views     — draw on a task's board (a view next to its graph), on a
//               canvas handed to the worker; the view sees that task
//   tabs      — open tabs of its own (or panes beside one, in a split) and
//               draw in them, on a canvas like a view; it hears what's typed
//               in the tab's prompt and the files dropped on it
//   images    — open image files from disk and images from the web: the
//               backend reads them, and only answers with images
// The worker API is described in plugins/README.md.

const pluginHost = {
  plugins: new Map(),   // id → { manifest, perms, worker, error }
  commands: new Map(),  // name → { id, description, usage }
  status: new Map(),    // id → { text, title }
  subs: new Map(),      // event → Set of ids
  topicSubs: new Map(), // id → Set of topic patterns (paw.events.on)
  calls: new Map(),     // req → { resolve, reject, timer }
  storage: new Map(),   // id → object
  views: new Map(),     // "plugin/name" → { id, name, label }
  tabViews: new Map(),  // "plugin/name" → { id, name, label, placeholder, menu }
  open: new Map(),      // view instance → { S, key, el, ro }
  toolCalls: new Map(), // call → { T, spec, answer, timer }: Paw Agent's calls of plugin tools
  seq: 1,
};

/** Names a plugin can't take. */
const BUILTIN_COMMANDS = new Set(["help", "model", "agent", "approval", "restart", "stop", "new", "task", "tasks", "factory", "factories", "sessions", "session", "open",
  "stats", "clear", "cd", "history", "plugins", "exit", "quit"]);

const PERMISSION_TEXT = {
  commands: tx("add slash commands and print in your tabs"),
  statusbar: tx("show text in the status bar"),
  events: tx("see your prompts, agent turns (time, tokens) and shell commands"),
  prompt: tx("put text in your prompt or send it to an agent"),
  shell: tx("run commands in your tab's shell"),
  network: tx("connect to the internet"),
  tasks: tx("read your plans and follow their progress"),
  views: tx("draw on a plan's board, next to its graph"),
  tabs: tx("open tabs of its own and draw in them"),
  images: tx("open image files from your disk and images from the web"),
  files: tx("list the files in your folders and open them in their apps"),
  "files-write": tx("copy, move, rename and make files and folders, and move them to the Trash"),
  text: tx("open the text files you give it and save your changes to them"),
  cluster: tx("see what runs in Agent Substrate on the Kubernetes clusters kubectl knows (it can't change anything there)"),
  kubernetes: tx("see the resources on the Kubernetes clusters kubectl knows, and their logs (never what Secrets hold)"),
  "kubernetes-write": tx("change resources on those clusters: apply, delete, scale and restart, each only after your yes in Paw's own dialog"),
};

// Runs first in every plugin's worker. `cfg` is filled in per plugin.
const PLUGIN_BOOTSTRAP = String.raw`
"use strict";
(() => {
  const cfg = self.__pawConfig;
  delete self.__pawConfig;
  const can = (p) => cfg.permissions.includes(p);
  if (!can("network") && !cfg.page) {
    // Best effort: the ways a worker reaches the network, gone. (A page's
    // CSP allows none at all.)
    for (const k of ["fetch", "XMLHttpRequest", "WebSocket", "EventSource", "importScripts", "WebTransport"]) {
      for (const o of [self, Object.getPrototypeOf(self), self.WorkerGlobalScope?.prototype]) { try { if (o) delete o[k]; } catch {} }
      try { Object.defineProperty(self, k, { value: undefined, writable: false, configurable: false }); } catch {}
    }
  }
  let seq = 0;
  const pending = new Map(), handlers = new Map(), listeners = new Map(), topicFns = new Map();
  const topicMatches = (p, t) => p === "*" || p === t || (p.endsWith("/*") && (t === p.slice(0, -2) || t.startsWith(p.slice(0, -1))));
  const post = (m) => postMessage(m);
  const call = (m) => new Promise((resolve, reject) => { const req = ++seq; pending.set(req, { resolve, reject }); post({ ...m, req }); });
  const tabId = (t) => (t && typeof t === "object" ? t.id : t ?? null);
  self.onmessage = async (e) => {
    // A page plugin hears only Paw's window, its parent.
    if (cfg.page && e.source !== parent) return;
    const m = e.data;
    if (m.type === "reply") {
      const p = pending.get(m.req); pending.delete(m.req);
      if (p) m.error ? p.reject(new Error(m.error)) : p.resolve(m.value);
    } else if (m.type === "command") {
      const h = handlers.get(m.name);
      try {
        const out = h ? await h(m.args, m.tab) : "";
        post({ type: "done", req: m.req, value: out == null ? "" : typeof out === "string" ? out : JSON.stringify(out, null, 2) });
      } catch (err) { post({ type: "done", req: m.req, error: String(err && err.message || err) }); }
    } else if (m.type === "topic-event") {
      for (const [p, fns] of topicFns) {
        if (!topicMatches(p, m.event.topic)) continue;
        for (const fn of [...fns]) { try { await fn(m.event); } catch (err) { console.error(err); } }
      }
    } else if (m.type === "event") {
      for (const fn of listeners.get(m.event) || []) { try { await fn(m.data); } catch (err) { console.error(err); } }
    } else if (m.type === "view-open") {
      const handler = (m.kind === "tab" ? tabViews : views).get(m.name);
      const on = new Map(), tools = new Map();
      const ctx = {
        canvas: m.canvas, width: m.width, height: m.height, dpr: m.dpr, theme: m.theme,
        on(event, fn) { if (!on.has(event)) on.set(event, []); on.get(event).push(fn); },
      };
      const set = (what) => post({ type: "tab-set", vid: m.vid, ...what });
      if (m.kind === "tab") Object.assign(ctx, {
        tab: m.tab, state: m.state ?? null,
        setState(state) { ctx.state = state ?? null; set({ state: ctx.state }); },
        setTitle(text) { set({ title: String(text ?? "") }); },
        setStatus(text) { set({ status: String(text ?? "") }); },
        setActions(list) { set({ actions: (list || []).map((a) => ({ id: String(a.id), label: String(a.label ?? a.id), title: String(a.title ?? ""), primary: !!a.primary, disabled: !!a.disabled, on: !!a.on, icon: typeof a.icon === "string" && /^\s*<svg[\s>]/i.test(a.icon) && a.icon.length <= 8000 ? a.icon : "" })) }); },
        setPlaceholder(text) { set({ placeholder: String(text ?? "") }); },
        setCursor(cursor) { set({ cursor: String(cursor ?? "") }); },
        // One of the plugin's tools (plugin.json's tools), answered by this tab:
        // handler(args) returns what Paw Agent gets (text, or JSON for an object).
        tool(name, fn) { tools.set(String(name), fn); set({ tools: [...tools.keys()] }); },
        // The text file Paw opened in this tab (needs "text"): read resolves to
        // { path, name, text, modified, size, readonly }; save to { modified, size }
        // and is refused if the file changed on disk since it was read ({ force: true }
        // saves anyway). ctx.file is its path (null: none).
        file: m.file ?? null,
        readText() { return call({ type: "text-read", vid: m.vid }); },
        saveText(text, opts) { return call({ type: "text-save", vid: m.vid, text: String(text ?? ""), force: !!(opts && opts.force) }); },
        statText() { return call({ type: "text-stat", vid: m.vid }); },
        // Unsaved changes: the tab shows it, and closing it asks first.
        setUnsaved(on) { set({ unsaved: !!on }); },
        // Gone: Paw Agent asks a tab what it shows with the plugin's tools.
        setContext() {},
        // A folder view (paw.tab's folders): change the folder of the tab it
        // shows, as typing cd there does. Paw then sends "open" { folder }.
        cd(path) { return call({ type: "tab-cd", tab: m.tab, path: String(path) }); },
      });
      else Object.assign(ctx, {
        task: m.task,
        select(step) { post({ type: "view-select", vid: m.vid, step: step == null ? null : String(step) }); },
      });
      if ("file" in m) ctx.file = m.file ?? null;
      openViews.set(m.vid, { ctx, on, tools });
      try { if (handler) await handler(ctx); } catch (err) { console.error(err); }
    } else if (m.type === "tool-call") {
      // Paw Agent calls one of the plugin's tools (plugin.json's tools) in this tab.
      const v = openViews.get(m.vid);
      if (!v) return; // another tab's
      const fn = v.tools.get(m.name);
      try {
        if (!fn) throw new Error("this tab doesn't answer " + m.name + " (ctx.tool adds it)");
        const out = await fn(m.args ?? {});
        post({ type: "tool-done", call: m.call, value: out == null ? "" : typeof out === "string" ? out : JSON.stringify(out) });
      } catch (err) { post({ type: "tool-done", call: m.call, error: String(err && err.message || err) }); }
    } else if (m.type === "view-event") {
      const v = openViews.get(m.vid);
      if (!v) return;
      if (m.event === "resize") Object.assign(v.ctx, m.data);
      if (m.event === "task") v.ctx.task = m.data;
      if (m.event === "file") v.ctx.file = m.data?.path ?? null;
      for (const fn of v.on.get(m.event) || []) { try { fn(m.data); } catch (err) { console.error(err); } }
      if (m.event === "close") openViews.delete(m.vid);
    }
  };
  const views = new Map(), tabViews = new Map(), openViews = new Map();
  // An image's bytes and what the backend says about it, framed (images.rs › frame).
  const unframe = (buf) => {
    const u8 = new Uint8Array(buf);
    const n = new DataView(buf).getUint32(0);
    return { info: JSON.parse(new TextDecoder().decode(u8.subarray(4, 4 + n))), bytes: u8.slice(4 + n).buffer };
  };
  self.paw = Object.freeze({
    id: cfg.id,
    version: cfg.version,
    /** Paw's language: "en", "de" or "tr". */
    language: cfg.language,
    /** A slash command: handler(args, tab) returns Markdown to show (or nothing). */
    command(name, opts, fn) {
      if (typeof opts === "function") { fn = opts; opts = {}; }
      handlers.set(name, fn);
      post({ type: "command", name, description: (opts && opts.description) || "", usage: (opts && opts.usage) || "" });
    },
    /** "prompt" { tab, text } · "turn" { tab, ok, ms, input, output, model, agent } · "command" { tab, command, code } */
    on(event, fn) {
      if (!listeners.has(event)) { listeners.set(event, []); post({ type: "subscribe", event }); }
      listeners.get(event).push(fn);
    },
    /** Topics (needs "events"): events that plugins, Paw and anything on this
     *  Mac (POST 127.0.0.1:4747/events/<topic>) send, and that factories
     *  (trigger: { topic }) and plugins hear. A topic is like "slack" or
     *  "scraper/team-chat"; a pattern also "slack/*" or "*". */
    events: Object.freeze({
      /** Send an event; data is JSON (64 KB at most). Resolves to its id. */
      emit(topic, data) { return call({ type: "events-emit", topic: String(topic), data: data === undefined ? null : data }); },
      /** Hear the events on a pattern: fn({ id, topic, source, time, data }).
       *  Only what comes while the plugin runs. Returns a function to stop. */
      on(pattern, fn) {
        pattern = String(pattern);
        if (!topicFns.has(pattern)) { topicFns.set(pattern, []); post({ type: "events-on", pattern }); }
        topicFns.get(pattern).push(fn);
        return () => {
          const l = topicFns.get(pattern) || [];
          const i = l.indexOf(fn); if (i >= 0) l.splice(i, 1);
          if (!l.length) { topicFns.delete(pattern); post({ type: "events-off", pattern }); }
        };
      },
      /** The newest events on a pattern (default "*"), oldest first. */
      recent(pattern, limit) { return call({ type: "events-recent", pattern: String(pattern || "*"), limit: +limit || 50 }); },
    }),
    /** Text in the status bar ("" removes it). */
    status(text, opts) { post({ type: "status", text: String(text == null ? "" : text), title: (opts && opts.title) || "" }); },
    /** Markdown in a tab's transcript. */
    print(tab, markdown) { post({ type: "print", tab: tabId(tab), markdown: String(markdown) }); },
    /** Put text in a tab's prompt, or send it ({ send: true }). */
    prompt(tab, text, opts) { return call({ type: "prompt", tab: tabId(tab), text: String(text), send: !!(opts && opts.send) }); },
    /** Run a command in a tab's shell; resolves to { code, output }. */
    run(tab, command) { return call({ type: "run", tab: tabId(tab), command: String(command) }); },
    /** The open tabs: { id, title, agent, model, cwd, active }. */
    tabs() { return call({ type: "tabs" }); },
    /** The tasks' plans (needs "tasks"); paw.on("task", fn) hears changes. */
    tasks() { return call({ type: "tasks" }); },
    /** A view on the task board, next to its graph (needs "views"). handler(ctx)
     *  gets ctx.canvas (an OffscreenCanvas), width, height, dpr, task, theme,
     *  ctx.on("resize" | "task" | "pointer" | "wheel" | "close", fn) and
     *  ctx.select(stepId) to show a step's details. */
    view(name, opts, handler) {
      if (typeof opts === "function") { handler = opts; opts = {}; }
      views.set(name, handler);
      post({ type: "view", name, label: (opts && opts.label) || name });
    },
    /** A kind of tab of the plugin's own (needs "tabs"): handler(ctx) is called
     *  for each one opened, with a canvas like a view's and ctx.tab, ctx.state,
     *  setState, setTitle, setStatus, setActions, setPlaceholder, setCursor, cd,
     *  tool (answers one of plugin.json's tools for Paw Agent beside it);
     *  ctx.on("input" | "drop" | "dropover" | "open" | "action" | "key" | "zoom" | "pointer" | "wheel" |
     *  "gesture" | "resize" | "visible" | "close", fn). opts: { label,
     *  placeholder, menu (offered in the new-tab menu; true by default),
     *  files (the kinds of file it shows, as MIME types: "image/*": /open of
     *  one shows it on the right in a tab like this: one on screen hears
     *  "open" { source, mime }, a new one starts with state { source }),
     *  folders (true: /open of a folder shows it the same way, with "open"
     *  { folder } or state { folder }; needs "files"), prompt (false: the tab
     *  has no prompt line; what it shows comes from /open, drops and clicks) }. */
    tab(name, opts, handler) {
      if (typeof opts === "function") { handler = opts; opts = {}; }
      tabViews.set(name, handler);
      post({ type: "tabview", name, label: (opts && opts.label) || name, placeholder: (opts && opts.placeholder) || "", menu: !(opts && opts.menu === false), files: (opts && opts.files) || [], folders: !!(opts && opts.folders), prompt: !(opts && opts.prompt === false) });
    },
    /** Open one of its tabs (needs "tabs"); resolves to the tab's id.
     *  opts: { state, title, split: "right" | "down", background }. */
    openTab(name, opts) {
      const o = opts || {};
      return call({ type: "open-tab", name: String(name), state: o.state ?? null, title: o.title ? String(o.title) : "", split: o.split || null, background: !!o.background });
    },
    /** Images from disk and the web (needs "images"). */
    images: Object.freeze({
      /** A path (~, relative to the tab's folder, file://) or an http(s) URL;
       *  resolves to { name, path | url, mime, size, modified, width, height,
       *  bitmap (an ImageBitmap), bytes (an ArrayBuffer) }. Refused unless it is an image.
       *  opts.thumb (16 to 1024): the bitmap at most that many pixels on its
       *  long side, and no bytes (width and height stay the image's own). */
      async load(source, opts) {
        const thumb = opts && opts.thumb ? Number(opts.thumb) : 0;
        const r = await call({ type: "image-load", source: String(source), tab: tabId(opts && opts.tab), thumb });
        const { info, bytes } = unframe(r.data);
        return { ...info, width: r.width, height: r.height, bitmap: r.bitmap, bytes };
      },
      /** Let the user pick an image file; resolves to its path, or null. */
      pick(opts) { return call({ type: "image-pick", tab: tabId(opts && opts.tab) }); },
      /** The images in the same folder as a file, by name (it included). */
      nearby(path) { return call({ type: "image-nearby", path: String(path) }); },
      /** A folder's images (a path, ~, or relative to the tab's folder; "."
       *  is the tab's folder): { path, name, images: [{ path, name, size }] },
       *  by name (img2 before img10). Refused unless it's a folder. */
      folder(path, opts) { return call({ type: "image-folder", path: String(path), tab: tabId(opts && opts.tab) }); },
    }),
    /** Folders and files (needs "files"). */
    files: Object.freeze({
      /** What's in a folder (a path, ~, or relative to the tab's folder; "."
       *  is the tab's folder): { path, name, parent, truncated, entries: [{ name,
       *  path, kind ("folder" | "file"), size, modified (ms), image, hidden, link }] },
       *  folders first, by name (b2 before b10). opts.hidden: dot files too. */
      list(path, opts) { return call({ type: "files-list", path: String(path), tab: tabId(opts && opts.tab), hidden: !!(opts && opts.hidden) }); },
      /** Open a file (or an image's URL) as /open does, from the plugin's
       *  tab: a text file in the terminal's editor, in a tab of its own; an
       *  image in the plugin tab that shows images (its files), beside this
       *  one; anything else (a folder too) in the desktop's app for it.
       *  Resolves to what it was: "text", "image", "file", "folder" or "url". */
      open(path, opts) { return call({ type: "files-open", path: String(path), tab: tabId(opts && opts.tab) }); },
      /** Show it in Finder (the file manager elsewhere), selected. */
      reveal(path) { return call({ type: "files-reveal", path: String(path) }); },
      /** Put full paths on the clipboard as text, one a line. */
      copyPaths(paths) { return call({ type: "files-copy-paths", paths: [].concat(paths).map(String) }); },
      // The rest change files (needs "files-write"). Paths are full paths.
      // Nothing is overwritten: copy, move and drop resolve to
      // { done: [new paths], failed: ["name: why"], copied: [those of done copied] }.
      /** Copy into a folder; a name already there gets " copy" (" copy 2"…). */
      copy(paths, folder) { return call({ type: "files-write", op: "copy", paths: [].concat(paths).map(String), dest: String(folder) }); },
      /** Move into a folder; one whose name is taken there stays where it is. */
      move(paths, folder) { return call({ type: "files-write", op: "move", paths: [].concat(paths).map(String), dest: String(folder) }); },
      /** Dropped on a folder, as Finder takes them: moved on the same disk,
       *  copied from another one (the originals stay). */
      drop(paths, folder) { return call({ type: "files-write", op: "drop", paths: [].concat(paths).map(String), dest: String(folder) }); },
      /** A new name in the same folder (refused if taken): its new path. */
      rename(path, name) { return call({ type: "files-write", op: "rename", path: String(path), name: String(name) }); },
      /** A new folder in a folder: name, or "untitled folder" (" 2"…): its path. */
      newFolder(folder, name) { return call({ type: "files-write", op: "new-folder", dest: String(folder), name: name == null ? null : String(name) }); },
      /** To the Trash (Put Back works): { done, failed }. Ask first (paw.ui.confirm). */
      trash(paths) { return call({ type: "files-write", op: "trash", paths: [].concat(paths).map(String) }); },
      /** Get Info: { path, name, kind, size, items, partial, created, modified,
       *  mode ("rwxr-xr-x"), readonly, hidden, link }; a folder's size and
       *  items are added up (for a few seconds at most: then partial). */
      info(path) { return call({ type: "files-info", path: String(path) }); },
    }),
    /** Popups over a plugin's tab (needs "tabs"); x and y are where on its
     *  canvas, as pointer events give them. */
    ui: Object.freeze({
      /** A menu: items { id, label, sub (a key, greyed), check, disabled } or
       *  "-" (a line). Resolves to the id picked, or null. */
      /** Open an http(s) or mailto link in the desktop's browser (mail app).
       *  For a link the user clicked: resolves when it's handed over. */
      openLink(url) { return call({ type: "ui-open-link", url: String(url) }); },
      menu(items, opts) { return call({ type: "ui-menu", items: [].concat(items), tab: tabId(opts && opts.tab), x: +((opts && opts.x) || 0), y: +((opts && opts.y) || 0) }); },
      /** "Are you sure?" with the question, Yes (opts.yes: its words) and No.
       *  Resolves to true or false. */
      confirm(question, opts) { return call({ type: "ui-confirm", question: String(question), detail: String((opts && opts.detail) || ""), yes: String((opts && opts.yes) || ""), tab: tabId(opts && opts.tab), x: +((opts && opts.x) || 0), y: +((opts && opts.y) || 0) }); },
      /** A text field over the canvas at x, y (width, height), with value
       *  (select: [from, to] of it selected). Resolves to the text when
       *  Return is pressed or it loses focus, or null on Esc. */
      input(opts) {
        const o = opts || {};
        return call({ type: "ui-input", tab: tabId(o.tab), x: +o.x || 0, y: +o.y || 0, width: +o.width || 160, height: +o.height || 22, value: String(o.value ?? ""), select: Array.isArray(o.select) ? o.select.map(Number) : null, align: o.align === "center" ? "center" : "left" });
      },
    }),
    /** HTTP through Paw (needs "network"): any http(s) host, localhost too, no
     *  CORS; Paw asks the user the first time a host is reached. A header
     *  value may hold {{secret:name}}: Paw fills in the secret saved with
     *  askSecret, only for the host it was saved for. */
    http: Object.freeze({
      /** opts: { method, headers, body (a string, or an object sent as JSON) };
       *  resolves to { ok, status, url, headers, text, json() }. */
      async request(url, opts) {
        const o = opts || {};
        const headers = { ...(o.headers || {}) };
        let body = o.body ?? null;
        if (body != null && typeof body !== "string") {
          body = JSON.stringify(body);
          if (!Object.keys(headers).some((k) => k.toLowerCase() === "content-type")) headers["Content-Type"] = "application/json";
        }
        const r = await call({ type: "http", url: String(url), method: String(o.method || "GET"), headers, body });
        return { ...r, ok: r.status >= 200 && r.status < 300, json() { return JSON.parse(r.text); } };
      },
      /** Paw asks the user for a secret (an access token) in its own field,
       *  keeps it in the Keychain for url's host and resolves to true (false:
       *  cancelled). opts: { label, detail }. */
      askSecret(name, url, opts) { return call({ type: "secret-ask", name: String(name), url: String(url), label: String((opts && opts.label) || ""), detail: String((opts && opts.detail) || "") }); },
      /** The host a secret is saved for, or null. Never the secret. */
      hasSecret(name) { return call({ type: "secret-has", name: String(name) }); },
      forgetSecret(name) { return call({ type: "secret-forget", name: String(name) }); },
    }),
    /** Agent Substrate on a Kubernetes cluster (needs "cluster"), read by Paw
     *  with your kubectl. Nothing here changes anything there. */
    cluster: Object.freeze({
      /** kubectl's contexts: { contexts: [names], connected: the one whose factories Paw shows, or null }. */
      contexts() { return call({ type: "cluster-contexts" }); },
      /** What Substrate has now, and what happened there: see plugins/README.md.
       *  opts: { context (default: the connected one, else kubectl's current),
       *  events, samples: only those after this number and time }. */
      substrate(opts) {
        const o = opts || {};
        return call({ type: "cluster-substrate", context: String(o.context || ""), events: +o.events || 0, samples: +o.samples || 0 });
      },
    }),
    /** Any resource on a Kubernetes cluster, through your kubectl: see
     *  plugins/README.md. o.context: default the connected one, else kubectl's
     *  current. Reading needs "kubernetes". */
    kube: Object.freeze({
      kinds(o) { return call({ type: "kube", what: "kinds", o: o || {} }); },
      list(o) { return call({ type: "kube", what: "list", o: o || {} }); },
      object(o) { return call({ type: "kube", what: "object", o: o || {} }); },
      describe(o) { return call({ type: "kube", what: "describe", o: o || {} }); },
      logs(o) { return call({ type: "kube", what: "logs", o: o || {} }); },
      // These change something (needs "kubernetes-write"). Paw shows what would
      // change and asks; { done: false } when the answer was no.
      apply(o) { return call({ type: "kube-change", op: "apply", o: o || {} }); },
      replace(o) { return call({ type: "kube-change", op: "replace", o: o || {} }); },
      remove(o) { return call({ type: "kube-change", op: "delete", o: o || {} }); },
      scale(o) { return call({ type: "kube-change", op: "scale", o: o || {} }); },
      restart(o) { return call({ type: "kube-change", op: "restart", o: o || {} }); },
    }),
    /** The plugin's own storage, kept between launches. */
    storage: Object.freeze({
      get: (key) => call({ type: "storage-get", key }),
      set: (key, value) => call({ type: "storage-set", key, value }),
    }),
  });
})();
`;

/** A tab as plugins see it. */
function pluginTab(S) {
  return S ? { id: S.pawId, title: tabLabel(S), agent: S.plugin ? null : S.agent.name, model: S.plugin ? null : S.model || modelOf(S), cwd: S.cwd, active: S.sid === activeId,
    // A plugin's tab: its kind ("plugin/name").
    view: S.plugin?.key ?? null } : null;
}
const tabByPluginId = (id) => (id ? [...sessions.values()].find((S) => S.pawId === id) : curS()) ?? curS();

function stopPlugins() {
  for (const v of [...pluginHost.open.values()]) closeBoardView(v.S);
  pluginHost.views.clear();
  pluginHost.tabViews.clear();
  for (const p of pluginHost.plugins.values()) p.worker?.terminate();
  for (const c of pluginHost.calls.values()) { clearTimeout(c.timer); c.reject(new Error(tx("The plugin was stopped"))); }
  for (const k of pluginHost.toolCalls.values()) { clearTimeout(k.timer); k.answer(false, "the plugin was stopped"); }
  pluginHost.toolCalls.clear();
  pluginHost.plugins.clear();
  pluginHost.commands.clear();
  pluginHost.status.clear();
  pluginHost.subs.clear();
  pluginHost.topicSubs.clear();
  pluginHost.calls.clear();
}

/** Start the plugins that are on (at launch, and when Settings changes them). */
function loadPlugins() {
  stopPlugins();
  pluginHost.loading = (async () => {
    let list = [];
    try { list = await invoke("plugins_installed", { withCode: true }); } catch { return; }
    for (const p of list) if (p.enabled && p.code != null) startPlugin(p.manifest, p.code, p);
    renderPluginStatus();
  })().finally(() => {
    pluginHost.loading = null;
    // Plugin tabs show "starting…" until their plugin is back, or that it's off.
    for (const P of panes.values()) if (sessions.get(P.sid)?.plugin) withPane(P, renderTaskView);
  });
  return pluginHost.loading;
}

function startPlugin(m, code, installed = {}) {
  if (m.kind === "page") return startPagePlugin(m, installed);
  const perms = new Set(m.permissions ?? []);
  const cfg = JSON.stringify({ id: m.id, version: m.version, permissions: [...perms], language: I18N.lang });
  // "ready" once its script has run: its commands are registered by then.
  const src = `self.__pawConfig = ${cfg};\n${PLUGIN_BOOTSTRAP}\n;\n${code}\n;postMessage({ type: "ready" });\n//# sourceURL=paw-plugin-${m.id}.js`;
  const url = URL.createObjectURL(new Blob([src], { type: "text/javascript" }));
  // Tools for Paw Agent and their skill: plugins from the official catalog only (reviewed).
  const entry = { manifest: m, perms, worker: null, error: null,
    tools: installed.tools_allowed ? (m.tools ?? []) : [], skill: installed.tools_allowed ? installed.skill ?? "" : "" };
  entry.ready = new Promise((resolve) => { entry.markReady = resolve; });
  try {
    entry.worker = new Worker(url);
  } catch (e) {
    entry.error = String(e);
    entry.markReady();
    pluginLog(m.id, `couldn't start: ${entry.error}`);
    pluginHost.plugins.set(m.id, entry);
    return;
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 5000);
  }
  entry.worker.onmessage = (e) => pluginMessage(entry, e.data).catch((err) => console.error(`plugin ${m.id}:`, err));
  entry.worker.onerror = (e) => {
    entry.error = `${e.message || "error"}${e.lineno ? ` (line ${e.lineno})` : ""}`;
    entry.markReady();
    console.error(`plugin ${m.id}: ${entry.error}`);
    pluginLog(m.id, `error: ${entry.error}`);
  };
  pluginHost.plugins.set(m.id, entry);
}

// ---------- page plugins: a web page in a sandboxed frame per tab ----------
// (docs/plugin-tools.md, "Two kinds of plugin".) Paw serves the page's files
// from pawplugin://<id>/ with a strict CSP (plugins.rs › page_response); the
// frame has sandbox="allow-scripts" only, so its origin is opaque. Its first
// script is the same plugin API as a worker's, talking to Paw by postMessage;
// Paw knows a page's messages by the frame they come from, never by origin.

/** A page plugin: no worker; each of its tabs is a frame. Its tab kind comes
 *  from its manifest (`tab`), so /open can use it before any tab is open. */
function startPagePlugin(m, installed = {}) {
  const id = m.id, t = m.tab ?? {};
  const entry = { manifest: m, perms: new Set(m.permissions ?? []), page: true, error: null,
    tools: installed.tools_allowed ? (m.tools ?? []) : [], skill: installed.tools_allowed ? installed.skill ?? "" : "",
    // To all its frames (events it subscribed to); a tab's own messages go to its frame (portOf).
    worker: { postMessage(msg) { for (const o of pluginHost.open.values()) if (o.pid === id && o.checked) o.port.postMessage(msg); }, terminate() {} } };
  entry.ready = Promise.resolve();
  entry.markReady = () => {};
  if (pluginHost.pagesUnsafe) {
    entry.error = pluginHost.pagesUnsafe;
    entry.worker = null;
  }
  pluginHost.plugins.set(id, entry);
  const files = (t.files ?? []).map(String).filter((f) => /^[a-z]+\/([a-z0-9.+-]+|\*)$/.test(f)).slice(0, 20);
  pluginHost.tabViews.set(`${id}/${t.name}`, { id, name: String(t.name), label: String(t.label ?? t.name).slice(0, 32), placeholder: "", menu: t.menu !== false, files, folders: false, prompt: false, page: true });
  pluginLog(id, "started (a page plugin)");
}

/** Where a message for one view goes: its frame (a page), else the plugin's worker. */
const portOf = (entry, vid) => pluginHost.open.get(vid)?.port ?? entry?.worker;

// A frame taken out of the window, or moved in it, loads its page again and
// loses what was in it. So the frames stay in a layer of their own over the
// panes, each at its tab's place (the element pageViewElement returns), and
// out of sight while the tab is.
let pageTimer = 0;
function pageLayer() {
  let l = document.querySelector(".page-layer");
  if (!l) $("panes").after(l = div("page-layer"));
  return l;
}

/** Put every page where its tab is now. */
function placePages() {
  const pages = [...pluginHost.open.values()].filter((o) => o.page);
  let shown = false;
  const at = pages.length ? pageLayer().getBoundingClientRect() : null;
  for (const o of pages) {
    const r = o.el.isConnected ? o.el.getBoundingClientRect() : null;
    const on = !!r && r.width > 0 && r.height > 0;
    shown ||= on;
    const pane = on ? o.el.closest(".pane") : null;
    const css = on ? `left:${r.left - at.left}px;top:${r.top - at.top}px;width:${r.width}px;height:${r.height}px` : null;
    // Out of sight it keeps its size: its page needn't lay itself out again.
    o.frame.classList.toggle("on", on);
    o.frame.classList.toggle("dimmed", !!pane && !pane.classList.contains("focused") && !!pane.closest(".panes.multi"));
    if (css && o.css !== css) o.frame.style.cssText = o.css = css;
  }
  // Its place can also change with nothing here hearing of it (a bar beside it).
  if (shown && !pageTimer) pageTimer = setInterval(placePages, 300);
  else if (!shown && pageTimer) { clearInterval(pageTimer); pageTimer = 0; }
}

/** A page plugin tab's frame: made once, handed the tab when its page is ready. */
function pageViewElement(S, key, v, entry) {
  const el = div("tk-viewhost pt-page");
  const frame = document.createElement("iframe");
  frame.setAttribute("sandbox", "allow-scripts");
  frame.setAttribute("referrerpolicy", "no-referrer");
  frame.setAttribute("allow", "");
  frame.title = pluginTabName(S);
  frame.src = `pawplugin://${v.id}/?lang=${encodeURIComponent(I18N.lang)}`;
  const vid = pluginHost.seq++;
  S.view = { key, el, vid, pid: v.id };
  const port = { postMessage: (msg, transfer) => frame.contentWindow?.postMessage(msg, "*", transfer ?? []) };
  const o = { S, key, el, pid: v.id, frame, port, page: true, checked: false, name: v.name };
  pluginHost.open.set(vid, o);
  pageLayer().appendChild(frame);
  setTimeout(() => {
    if (S.view?.vid !== vid) return;
    placePages();
    const size = () => { const r = el.getBoundingClientRect(); return { width: Math.max(1, Math.round(r.width)), height: Math.max(1, Math.round(r.height)), dpr: devicePixelRatio || 1 }; };
    o.size = size;
    o.ro = new ResizeObserver(() => {
      placePages();
      if (o.checked && el.isConnected) port.postMessage({ type: "view-event", vid, event: "resize", data: size() });
    });
    o.ro.observe(el);
    o.io = new IntersectionObserver((es) => o.checked && port.postMessage({ type: "view-event", vid, event: "visible", data: es.some((e) => e.isIntersecting) }));
    o.io.observe(el);
  }, 0);
  return el;
}

/** The bridge check failed in a page (Tauri's objects visible there, or Paw's
 *  window readable): no page plugin runs in this window. */
function pagesUnsafe(o, bridge) {
  const why = `the page's sandbox check failed (${JSON.stringify(bridge).slice(0, 300)}), so page plugins are off`;
  pluginHost.pagesUnsafe = why;
  console.error(`plugin ${o.pid}: ${why}`);
  pluginLog(o.pid, why);
  for (const [, x] of [...pluginHost.open]) if (x.page) closeBoardView(x.S);
  for (const p of pluginHost.plugins.values()) if (p.page) { p.error = why; p.worker = null; }
  for (const P of panes.values()) withPane(P, renderTaskView);
}

const TAURI_GLOBALS = ["__TAURI_INTERNALS__", "__TAURI__", "__TAURI_IPC__", "__TAURI_METADATA__", "__TAURI_INVOKE_KEY__", "isTauri", "ipc"];

/** A message from a page plugin's frame. */
async function pageMessage(vid, o, m) {
  if (!m || typeof m !== "object" || typeof m.type !== "string") return;
  const entry = pluginHost.plugins.get(o.pid);
  if (!entry || !entry.worker) return;
  if (m.type === "page-hello") {
    // From Paw's own first script in the page (the page's own scripts come
    // after it). Another one: the page loaded again, and gets its tab again.
    if (o.helloSeen && !o.checked) return;
    o.helloSeen = true;
    o.checked = o.opened = false;
    const b = m.bridge ?? {};
    const bad = !Array.isArray(b.seen) || b.seen.some((k) => TAURI_GLOBALS.includes(k)) || b.window_readable || b.top_readable || b.origin !== "null";
    if (bad) return pagesUnsafe(o, b);
    o.checked = true;
    return;
  }
  // Nothing counts before the page passed its check (its first script makes it).
  if (!o.checked) return;
  const S = o.S;
  switch (m.type) {
    case "ready":
      if (o.opened || S.view?.vid !== vid) return;
      o.opened = true;
      return o.port.postMessage({ type: "view-open", kind: "tab", vid, name: o.name, tab: S.pawId, state: S.plugin?.state ?? null, file: S.plugin?.file ?? null,
        ...(o.size ? o.size() : {}), theme: boardTheme() });
    case "page-key": {
      // A ⌘ key the page didn't use: as if pressed in Paw's window.
      const k = { key: String(m.key ?? ""), code: String(m.code ?? ""), metaKey: !!m.meta, ctrlKey: !!m.ctrl, shiftKey: !!m.shift, altKey: !!m.alt, bubbles: true, cancelable: true };
      if (!k.metaKey && !k.ctrlKey) return;
      document.dispatchEvent(new KeyboardEvent("keydown", k));
      return;
    }
    case "page-focus": {
      if (S.plugin) {
        S.plugin.usedAt = Date.now();
        if (S.plugin.changedBy) { S.plugin.changedBy = null; inPane(S, () => renderPluginHead(S)); }
      }
      const P = paneOf(S);
      if (P && focusedPane !== P) focusPane(P, false);
      return;
    }
    // A page plugin's tab kind is its manifest's; no commands or board views.
    case "tabview": case "view": case "command": return;
  }
  // The rest as a worker's, answered to this frame, about this tab only.
  o.entry ??= Object.create(entry, { worker: { value: o.port } });
  return pluginMessage(o.entry, "vid" in m ? { ...m, vid } : m);
}

window.addEventListener("message", (e) => {
  if (!e.source) return;
  for (const [vid, o] of pluginHost.open) {
    if (o.frame && o.frame.contentWindow === e.source) {
      pageMessage(vid, o, e.data).catch((err) => console.error(`plugin ${o.pid}:`, err));
      return;
    }
  }
});

const pluginLog = (id, message) => invoke("plugin_log", { id, message }).catch(() => {});
const reply = (entry, req, value, error) => entry.worker?.postMessage({ type: "reply", req, value, error });

async function pluginStorage(id) {
  if (!pluginHost.storage.has(id)) pluginHost.storage.set(id, await invoke("plugin_storage_get", { id }).catch(() => ({})));
  return pluginHost.storage.get(id);
}

async function pluginMessage(entry, m) {
  const id = entry.manifest.id;
  const need = (perm) => {
    if (entry.perms.has(perm)) return true;
    console.warn(`plugin ${id}: needs the “${perm}” permission for ${m.type}`);
    pluginLog(id, `refused ${m.type}: needs the “${perm}” permission`);
    if (m.req) reply(entry, m.req, null, `This plugin doesn't have the “${perm}” permission.`);
    return false;
  };
  switch (m.type) {
    case "ready":
      entry.markReady();
      pluginLog(id, `started (${[...pluginHost.commands.entries()].filter(([, c]) => c.id === id).map(([n]) => "/" + n).join(" ") || "no commands"})`);
      return;
    case "cluster-contexts": case "cluster-substrate": {
      // Which clusters there are: also for "kubernetes".
      if (!(m.type === "cluster-contexts" && entry.perms.has("kubernetes")) && !need("cluster")) return;
      try {
        reply(entry, m.req, m.type === "cluster-contexts"
          ? { contexts: await invoke("cluster_contexts"), connected: factoryState.cluster?.context || null }
          : await invoke("cluster_substrate", { context: String(m.context ?? ""), events: +m.events || 0, samples: +m.samples || 0 }));
      } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "kube": {
      if (!need("kubernetes")) return;
      const o = m.o || {}, text = (k) => String(o[k] ?? "");
      const cmd = { kinds: "kube_kinds", list: "kube_list", object: "kube_object", describe: "kube_describe", logs: "kube_logs" }[m.what];
      if (!cmd) { reply(entry, m.req, null, `Unknown question “${m.what}”`); return; }
      try {
        reply(entry, m.req, await invoke(cmd, { context: text("context"), kind: text("kind"), namespace: text("namespace"), name: text("name"), selector: text("selector"),
          container: text("container"), previous: !!o.previous, lines: Math.max(1, o.lines | 0 || 500) }));
      } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "kube-change": {
      if (!need("kubernetes-write")) return;
      try { reply(entry, m.req, await kubeChange(entry, String(m.op), m.o || {})); } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "command": {
      if (!need("commands")) return;
      const name = String(m.name ?? "").replace(/^\//, "").toLowerCase();
      if (!/^[a-z][a-z0-9-]{1,30}$/.test(name) || BUILTIN_COMMANDS.has(name)) return console.warn(`plugin ${id}: can't use /${name}`);
      const taken = pluginHost.commands.get(name);
      if (taken && taken.id !== id) return console.warn(`plugin ${id}: /${name} belongs to ${taken.id}`);
      pluginHost.commands.set(name, { id, description: String(m.description ?? ""), usage: String(m.usage ?? "") });
      return;
    }
    case "events-emit": {
      if (!need("events")) return;
      try { reply(entry, m.req, (await invoke("events_emit", { topic: String(m.topic ?? ""), source: `plugin:${id}`, data: m.data ?? null })).id); }
      catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "events-recent": {
      if (!need("events")) return;
      try { reply(entry, m.req, await invoke("events_recent", { pattern: String(m.pattern || "*"), limit: Math.min(+m.limit || 50, 500) })); }
      catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "events-on": case "events-off": {
      if (!need("events")) return;
      const p = String(m.pattern ?? "");
      if (!topicPatternOk(p)) return pluginLog(id, `can't listen to “${p}”: not a topic pattern`);
      if (!pluginHost.topicSubs.has(id)) pluginHost.topicSubs.set(id, new Set());
      pluginHost.topicSubs.get(id)[m.type === "events-on" ? "add" : "delete"](p);
      return;
    }
    case "subscribe":
      if (m.event === "task") { if (!need("tasks")) return; }
      else if (!need("events")) return;
      if (!["prompt", "turn", "command", "task"].includes(m.event)) return;
      if (!pluginHost.subs.has(m.event)) pluginHost.subs.set(m.event, new Set());
      pluginHost.subs.get(m.event).add(id);
      return;
    case "status":
      if (!need("statusbar")) return;
      if (m.text) pluginHost.status.set(id, { text: String(m.text).slice(0, 60), title: String(m.title ?? "").slice(0, 300) });
      else pluginHost.status.delete(id);
      renderPluginStatus();
      return;
    case "print": {
      if (!need("commands")) return;
      const S = tabByPluginId(m.tab);
      if (S) info(S, pluginOutputHtml(entry.manifest, m.markdown));
      return;
    }
    case "prompt": {
      if (!need("prompt")) return;
      const S = tabByPluginId(m.tab);
      if (!S) return reply(entry, m.req, null, "No such tab");
      if (m.send) { await sendToAgent(S, m.text); return reply(entry, m.req, true); }
      if (S.sid === activeId) {
        const ta = $("input");
        ta.value = m.text;
        autosize();
        updateGlyph();
        ta.focus();
      } else S.draft = m.text;
      return reply(entry, m.req, true);
    }
    case "run": {
      if (!need("shell")) return;
      const S = tabByPluginId(m.tab);
      if (!S) return reply(entry, m.req, null, "No such tab");
      if (S.shellBusy) return reply(entry, m.req, null, "That tab's shell is busy");
      (S.pluginRuns ??= []).push({ entry, req: m.req });
      runShell(S, m.command);
      return;
    }
    case "tabs":
      return reply(entry, m.req, openTabs.map((sid) => pluginTab(sessions.get(sid))).filter(Boolean));
    case "tasks":
      if (!need("tasks")) return;
      return reply(entry, m.req, [...sessions.values()].filter((S) => S.task).map(pluginTask));
    case "view": {
      if (!need("views")) return;
      const name = String(m.name ?? "").slice(0, 40);
      if (!name) return;
      pluginHost.views.set(`${id}/${name}`, { id, name, label: String(m.label ?? name).slice(0, 24) });
      for (const P of panes.values()) withPane(P, renderTaskView);
      return;
    }
    case "tabview": {
      if (!need("tabs")) return;
      const name = String(m.name ?? "").slice(0, 40);
      if (!name) return;
      const files = (Array.isArray(m.files) ? m.files : []).map(String).filter((f) => /^[a-z]+\/([a-z0-9.+-]+|\*)$/.test(f)).slice(0, 20);
      // Folders: only with "files", which lists them.
      const folders = !!m.folders && entry.perms.has("files");
      pluginHost.tabViews.set(`${id}/${name}`, { id, name, label: String(m.label ?? name).slice(0, 32), placeholder: String(m.placeholder ?? "").slice(0, 120), menu: m.menu !== false, files, folders, prompt: m.prompt !== false });
      // Its tabs (restored, or open while it restarted) can show it now.
      for (const P of panes.values()) withPane(P, renderTaskView);
      return;
    }
    case "open-tab": {
      if (!need("tabs")) return;
      const key = `${id}/${String(m.name ?? "")}`;
      if (!pluginHost.tabViews.has(key)) return reply(entry, m.req, null, `No tab “${m.name}”: paw.tab() adds it first`);
      const S = await openPluginTab(key, { state: m.state, title: String(m.title ?? "").slice(0, 80), split: ["right", "down"].includes(m.split) ? m.split : null, background: !!m.background });
      return S ? reply(entry, m.req, S.pawId) : reply(entry, m.req, null, "The tab couldn't be opened");
    }
    case "tab-set": {
      const v = pluginHost.open.get(m.vid);
      const S = v?.S;
      if (!S?.plugin || S.view?.pid !== id) return;
      const p = S.plugin;
      if ("state" in m) {
        const size = JSON.stringify(m.state ?? null).length;
        if (size > 64 * 1024) return console.warn(`plugin ${id}: a tab's state is kept up to 64 KB (this one: ${size} bytes)`);
        p.state = m.state ?? null;
        saveWorkspaceSoon();
      }
      if ("title" in m) { p.title = String(m.title).slice(0, 80); refresh(S); }
      if ("status" in m) p.status = String(m.status).slice(0, 200);
      if ("placeholder" in m) { p.placeholder = String(m.placeholder).slice(0, 120); inPane(S, renderHeader); }
      if ("actions" in m) p.actions = (m.actions ?? []).slice(0, 12);
      if ("unsaved" in m && !!m.unsaved !== !!p.unsaved) { p.unsaved = !!m.unsaved; refresh(S); }
      // The tools this tab answers (ctx.tool): Paw Agent's calls go to a tab that does.
      if ("tools" in m) v.tools = (Array.isArray(m.tools) ? m.tools : []).map(String).slice(0, 32);
      if ("cursor" in m) { const c = v.el.querySelector("canvas"); if (c) c.style.cursor = /^[a-z-]{0,20}$/.test(m.cursor) ? m.cursor : ""; }
      if ("status" in m || "actions" in m || "title" in m) inPane(S, () => renderPluginHead(S));
      return;
    }
    case "image-load": {
      if (!need("images")) return;
      const S = tabByPluginId(m.tab);
      try {
        const data = await invoke("image_load", { source: String(m.source ?? ""), cwd: S?.cwd ?? null });
        const n = new DataView(data).getUint32(0);
        const info = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 4, n)));
        const thumb = Math.min(1024, Math.max(16, Math.round(Number(m.thumb) || 0)));
        const { bitmap, width, height } = await decodeImage(new Uint8Array(data, 4 + n), info.mime, m.thumb ? thumb : 0);
        // A thumbnail goes without the bytes.
        const out = m.thumb ? data.slice(0, 4 + n) : data;
        entry.worker?.postMessage({ type: "reply", req: m.req, value: { data: out, bitmap, width, height } }, [out, bitmap]);
      } catch (e) {
        reply(entry, m.req, null, String(e?.message ?? e));
      }
      return;
    }
    case "image-pick": {
      if (!need("images")) return;
      const S = tabByPluginId(m.tab);
      try { reply(entry, m.req, await invoke("image_pick", { cwd: S?.cwd ?? null })); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "image-folder": {
      if (!need("images")) return;
      const S = tabByPluginId(m.tab);
      try { reply(entry, m.req, await invoke("image_folder", { path: String(m.path ?? ""), cwd: S?.cwd ?? null })); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "files-list": {
      if (!need("files")) return;
      const S = tabByPluginId(m.tab);
      try { reply(entry, m.req, await invoke("files_list", { path: String(m.path ?? ""), cwd: S?.cwd ?? null, hidden: !!m.hidden })); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "files-open": {
      if (!need("files")) return;
      const S = tabByPluginId(m.tab);
      try {
        const p = await invoke("open_probe", { source: String(m.path ?? ""), cwd: S?.cwd ?? null });
        await openProbed(S, p);
        reply(entry, m.req, p.kind);
      } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "files-reveal": {
      if (!need("files")) return;
      try { reply(entry, m.req, await invoke("reveal_path", { path: String(m.path ?? "") })); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "files-copy-paths": {
      if (!need("files")) return;
      const paths = (Array.isArray(m.paths) ? m.paths : []).map(String).filter((p) => p.startsWith("/")).slice(0, 10000);
      await copyText(paths.join("\n"));
      return reply(entry, m.req, paths.length);
    }
    case "files-write": {
      if (!need("files-write")) return;
      const paths = (Array.isArray(m.paths) ? m.paths : []).map(String).slice(0, 10000);
      const call = {
        copy: () => invoke("files_copy", { sources: paths, dest: String(m.dest ?? "") }),
        move: () => invoke("files_move", { sources: paths, dest: String(m.dest ?? "") }),
        drop: () => invoke("files_drop", { sources: paths, dest: String(m.dest ?? "") }),
        rename: () => invoke("files_rename", { path: String(m.path ?? ""), name: String(m.name ?? "") }),
        "new-folder": () => invoke("files_new_folder", { parent: String(m.dest ?? ""), name: m.name == null ? null : String(m.name) }),
        trash: () => invoke("files_trash", { paths }),
      }[m.op];
      if (!call) return reply(entry, m.req, null, `Unknown file operation “${m.op}”`);
      try { reply(entry, m.req, await call()); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "text-read": case "text-save": case "text-stat": {
      if (!need("text")) return;
      const S = pluginHost.open.get(m.vid)?.S;
      if (!S?.plugin || S.view?.pid !== id) return reply(entry, m.req, null, "No such tab");
      // Only the file Paw opened in this tab (/open, the File Browser), never one the plugin names.
      const path = S.plugin.file;
      if (!path) return reply(entry, m.req, null, tx("This tab has no file open."));
      try {
        if (m.type === "text-stat") return reply(entry, m.req, await invoke("text_stat", { path }));
        if (m.type === "text-read") {
          const t = await invoke("text_read", { path });
          S.plugin.stamp = { modified: t.modified, size: t.size };
          return reply(entry, m.req, t);
        }
        const was = m.force ? {} : S.plugin.stamp ?? {};
        const r = await invoke("text_save", { path, text: String(m.text ?? ""), modified: was.modified ?? null, size: was.size ?? null });
        S.plugin.stamp = r;
        return reply(entry, m.req, r);
      } catch (e) { return reply(entry, m.req, null, String(e?.message ?? e)); }
    }
    case "files-info": {
      if (!need("files")) return;
      try { reply(entry, m.req, await invoke("files_info", { path: String(m.path ?? "") })); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "tab-cd": {
      if (!need("tabs")) return;
      const T = tabByPluginId(m.tab);
      if (!T?.plugin?.key?.startsWith(`${id}/`)) return reply(entry, m.req, null, "That tab isn't the plugin's");
      try { reply(entry, m.req, await folderViewCd(T, String(m.path ?? ""))); } catch (e) { reply(entry, m.req, null, e.message); }
      return;
    }
    case "ui-open-link": {
      if (!need("tabs")) return;
      const url = String(m.url ?? "");
      if (!/^(https?:\/\/|mailto:)/i.test(url)) return reply(entry, m.req, null, "Only http(s) and mailto links open");
      try { await invoke("open_url", { url }); reply(entry, m.req, true); }
      catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "ui-menu": case "ui-confirm": case "ui-input": {
      if (!need("tabs")) return;
      const S = tabByPluginId(m.tab);
      const at = S?.plugin?.key?.startsWith(`${id}/`) ? pluginCanvasPoint(S, m.x, m.y) : null;
      if (!at) return reply(entry, m.req, null, "That tab isn't on screen");
      if (m.type === "ui-menu") return reply(entry, m.req, await pluginMenu(at, m.items));
      if (m.type === "ui-confirm") return reply(entry, m.req, await pluginConfirm(at, m));
      return reply(entry, m.req, await pluginInput(S, at, m));
    }
    case "image-nearby": {
      if (!need("images")) return;
      try { reply(entry, m.req, await invoke("image_nearby", { path: String(m.path ?? "") })); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "view-select": {
      const v = pluginHost.open.get(m.vid);
      if (!v?.S.task) return;
      v.S.task.selected = m.step && v.S.task.steps.some((s) => s.id === m.step) ? m.step : null;
      inPane(v.S, renderTaskView);
      v.S.pluginTaskAt = 0; // the view hears it now (it draws the selection)
      pluginTaskChanged(v.S);
      return;
    }
    case "http": {
      if (!need("network")) return;
      const args = { id, method: String(m.method ?? "GET"), url: String(m.url ?? ""), headers: Object.fromEntries(Object.entries(m.headers || {}).map(([k, v]) => [String(k), String(v)])), body: m.body == null ? null : String(m.body) };
      try {
        let r;
        try { r = await invoke("plugin_http_request", args); } catch (e) {
          const origin = String(e).match(/^PAW_HTTP_NOT_APPROVED (\S+)/)?.[1];
          if (!origin) throw e;
          if (!await pluginApproveOrigin(entry, origin)) throw tx("You didn't let {name} connect to {host}.", { name: entry.manifest.name, host: origin });
          r = await invoke("plugin_http_request", args);
        }
        reply(entry, m.req, r);
      } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "secret-ask": {
      if (!need("network")) return;
      try {
        const value = await pawDialog({
          head: entry.manifest.name,
          text: tx("{label} for {host}", { label: String(m.label || m.name).slice(0, 60), host: new URL(String(m.url)).origin }),
          detail: (m.detail ? String(m.detail).slice(0, 300) + "\n" : "") + tx("Paw keeps it in the Keychain and sends it only to this host; the plugin never sees it."),
          field: true, yes: tx("Save"),
        });
        if (value == null) return reply(entry, m.req, false);
        await invoke("plugin_secret_set", { id, name: String(m.name), url: String(m.url), value });
        reply(entry, m.req, true);
      } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "secret-has": case "secret-forget": {
      if (!need("network")) return;
      try { reply(entry, m.req, await invoke(m.type === "secret-has" ? "plugin_secret_has" : "plugin_secret_delete", { id, name: String(m.name) }) ?? null); } catch (e) { reply(entry, m.req, null, String(e?.message ?? e)); }
      return;
    }
    case "storage-get": {
      const data = await pluginStorage(id);
      return reply(entry, m.req, m.key == null ? data : data[m.key] ?? null);
    }
    case "storage-set": {
      const data = await pluginStorage(id);
      if (m.value === undefined || m.value === null) delete data[m.key];
      else data[m.key] = m.value;
      try { await invoke("plugin_storage_set", { id, data }); reply(entry, m.req, true); } catch (e) { reply(entry, m.req, null, String(e)); }
      return;
    }
    case "tool-done": {
      const k = pluginHost.toolCalls.get(m.call);
      if (!k || k.T.view?.pid !== id) return;
      pluginHost.toolCalls.delete(m.call);
      clearTimeout(k.timer);
      if (m.error != null) return k.answer(false, m.error);
      k.answer(true, String(m.value ?? ""));
      // A change Paw Agent made: said in the tab's head until the user acts there.
      if (k.spec.changes) { k.T.plugin.changedBy = k.agent; inPane(k.T, () => renderPluginHead(k.T)); }
      return;
    }
    case "done": {
      const c = pluginHost.calls.get(m.req);
      if (!c) return;
      pluginHost.calls.delete(m.req);
      clearTimeout(c.timer);
      m.error ? c.reject(new Error(m.error)) : c.resolve(m.value);
      return;
    }
  }
}

function pluginOutputHtml(m, markdown) {
  return `<div class="plugin-out"><span class="plugin-tag">${esc(m.name)}</span><div class="md">${renderMarkdown(String(markdown ?? ""), true)}</div></div>`;
}

/** A plugin's slash command; false when no plugin has it. */
async function runPluginCommand(S, name, args, echo) {
  // Plugins still starting (launch, or just changed in Settings): wait for them, briefly.
  if (!pluginHost.commands.has(name) && pluginHost.loading) await pluginHost.loading;
  const pending = [...pluginHost.plugins.values()].map((p) => p.ready);
  if (!pluginHost.commands.has(name) && pending.length) await Promise.race([Promise.all(pending), new Promise((r) => setTimeout(r, 2000))]);
  const cmd = pluginHost.commands.get(name);
  const entry = cmd && pluginHost.plugins.get(cmd.id);
  if (!entry?.worker) return false;
  echo();
  const req = pluginHost.seq++;
  const out = new Promise((resolve, reject) => {
    const timer = setTimeout(() => { pluginHost.calls.delete(req); reject(new Error(tx("/{name} didn't answer within 60 s", { name }))); }, 60_000);
    pluginHost.calls.set(req, { resolve, reject, timer });
  });
  entry.worker.postMessage({ type: "command", req, name, args, tab: pluginTab(S) });
  try {
    const md = await out;
    if (String(md).trim()) info(S, pluginOutputHtml(entry.manifest, md));
  } catch (e) {
    sys(S, `✗ ${entry.manifest.name}: ${e.message}`);
  }
  return true;
}

/** Topic patterns, as events.rs takes them. */
function topicMatches(pattern, topic) {
  if (pattern === "*") return true;
  if (pattern.endsWith("/*")) { const b = pattern.slice(0, -2); return topic === b || topic.startsWith(b + "/"); }
  return pattern === topic;
}
function topicPatternOk(p) {
  const t = p === "*" ? "x" : p.replace(/\/\*$/, "");
  return t.length <= 100 && /^[a-z0-9._-]+(\/[a-z0-9._-]+)*$/.test(t);
}

/** An event on a topic: to each plugin listening to it (its own events too).
 *  Returns the ones it went to. */
function pluginTopicEvent(ev) {
  const to = [];
  for (const [id, pats] of pluginHost.topicSubs) {
    if (![...pats].some((p) => topicMatches(p, ev.topic))) continue;
    const worker = pluginHost.plugins.get(id)?.worker;
    if (!worker) continue;
    worker.postMessage({ type: "topic-event", event: ev });
    to.push(id);
  }
  return to;
}

/** Tell the plugins that listen. */
function pluginEvent(event, data) {
  const ids = pluginHost.subs.get(event);
  if (!ids?.size) return;
  for (const id of ids) pluginHost.plugins.get(id)?.worker?.postMessage({ type: "event", event, data });
}

/** A shell command a plugin ran has finished: give it the output. */
function pluginShellDone(S, code) {
  const run = S.pluginRuns?.shift();
  if (!run) return;
  reply(run.entry, run.req, { code, output: (S.shellPending?.out ?? []).join("\n") });
}

function renderPluginStatus() {
  const items = [...pluginHost.status.entries()].map(([id, s]) => {
    const m = pluginHost.plugins.get(id)?.manifest;
    return `<span class="sl-plugin" title="${esc(`${m?.name ?? id}${s.title ? ": " + s.title : ""}`)}">${esc(s.text)}</span>`;
  }).join("");
  for (const P of panes.values()) {
    const el = P.root.querySelector('[data-id="sl-plugins"]');
    if (el) el.innerHTML = items;
  }
}

/** /plugins: what's installed and running, and their commands. */
async function pluginsListHtml() {
  let list = [];
  try { list = await invoke("plugins_installed", { withCode: false }); } catch {}
  if (!list.length) return `<span class="dim">${tx("No plugins installed. Settings › Plugins lists the ones available.")}</span>`;
  const rows = list.map((p) => {
    const m = p.manifest;
    const run = pluginHost.plugins.get(m.id);
    const state = !p.enabled ? `<span class="dim">${tx("off")}</span>` : run?.error ? `<span class="err">${tx("error: {error}", { error: esc(run.error) })}</span>` : `<span class="ok">${tx("on")}</span>`;
    const cmds = [...pluginHost.commands.entries()].filter(([, c]) => c.id === m.id).map(([n]) => `<span class="cmd">/${esc(n)}</span>`).join(" ");
    return `${esc(m.name)} <span class="dim">${esc(m.version)} · ${esc(m.author || tx("unknown author"))}</span>  ${state}${cmds ? "  " + cmds : ""}`;
  });
  return `<span class="help-h">${tx("Plugins")}</span>\n${rows.join("\n")}\n<span class="dim">${tx("Settings › Plugins installs, updates and turns them off.")}</span>`;
}

/** Help rows for plugin commands. */
function pluginHelpRows(row) {
  return [...pluginHost.commands.entries()].map(([n, c]) => row(`/${n}${c.usage ? " " + c.usage : ""}`, c.description || tx("from {plugin}", { plugin: pluginHost.plugins.get(c.id)?.manifest.name ?? c.id })));
}

// ---------- views on the task board ----------
// A plugin's view replaces the graph on a task's board (the switch in the
// board's head). Its canvas is handed to the plugin's worker once and kept
// across the board's redraws; pointer and wheel events, size changes and the
// task's updates go to the worker as they happen.

/** A task as plugins see it. */
function pluginTask(T) {
  const t = T.task;
  return {
    id: t.id, tab: T.pawId, title: t.title || t.goal?.split("\n")[0] || "New task", state: t.state, cwd: T.cwd, planner: T.agent.name,
    selected: t.selected ?? null, startedAt: t.startedAt ?? null, endedAt: t.endedAt ?? null,
    steps: t.steps.map((s) => ({
      id: s.id, title: s.title, agent: stepModelName(s), model: s.model ?? null, needs: [...s.needs], edits: !!s.edits,
      state: stepView(s), startedAt: s.startedAt ?? null, endedAt: s.endedAt ?? null,
    })),
  };
}

/** The views plugins offer for the board. */
const boardViews = () => [...pluginHost.views.entries()].filter(([, v]) => pluginHost.plugins.get(v.id)?.worker);

function boardTheme() {
  const cs = getComputedStyle($("task-view") ?? document.body);
  const v = (n, d) => cs.getPropertyValue(n).trim() || d;
  return { fg: v("--t-fg", "#e4e4e7"), bg: v("--t-bg-solid", "#101014"), accent: v("--t-accent", "#7dcfff"), dim: v("--t-dim", "#8b8f98"),
    dark: matchMedia("(prefers-color-scheme: dark)").matches,
    // For pages (text and editors): the terminal's font and colors.
    mono: v("--mono", "ui-monospace, monospace"), size: fontSize(), selection: v("--t-selection", "rgba(125,207,255,.3)"),
    border: v("--t-border", "rgba(127,127,127,.2)"), green: v("--t-green", "#9ece6a"), red: v("--t-red", "#f7768e"),
    yellow: v("--t-yellow", "#e0af68"), purple: v("--t-purple", "#bb9af7"), strong: v("--t-strong", "#ffffff") };
}

/** The element showing the tab's plugin view (made, and handed to the plugin, once). */
const boardViewElement = (S, key) => pluginViewElement(S, key, "board");

/** A plugin's canvas in a tab: a view on a task's board ("board") or a tab
 *  of the plugin's own ("tab"). Made, and handed to the plugin, once. */
function pluginViewElement(S, key, kind) {
  if (S.view?.key === key) return S.view.el;
  closeBoardView(S);
  const v = (kind === "tab" ? pluginHost.tabViews : pluginHost.views).get(key);
  const entry = v && pluginHost.plugins.get(v.id);
  if (!entry?.worker) return null;
  if (entry.page) return pageViewElement(S, key, v, entry);
  const el = div("tk-viewhost");
  const canvas = document.createElement("canvas");
  el.appendChild(canvas);
  const vid = pluginHost.seq++;
  S.view = { key, el, vid, pid: v.id };
  pluginHost.open.set(vid, { S, key, el });
  const send = (event, data) => entry.worker.postMessage({ type: "view-event", vid, event, data });
  let off;
  try { off = canvas.transferControlToOffscreen(); } catch (e) { el.textContent = tx("This view can't draw here: {error}", { error: e.message }); return el; }
  const size = () => {
    const r = el.getBoundingClientRect();
    return { width: Math.max(1, Math.round(r.width)), height: Math.max(1, Math.round(r.height)), dpr: devicePixelRatio || 1 };
  };
  // Open it once it's on the page (a timer, not an animation frame: those
  // pause while the window is hidden, and the view would never open).
  setTimeout(() => {
    if (S.view?.vid !== vid) return;
    if (kind === "tab") syncFolderView(S);
    const what = kind === "tab" ? { kind, tab: S.pawId, state: S.plugin?.state ?? null } : { kind, task: pluginTask(S) };
    entry.worker.postMessage({ type: "view-open", vid, name: v.name, canvas: off, ...size(), ...what, theme: boardTheme() }, [off]);
    const ro = new ResizeObserver(() => send("resize", size()));
    ro.observe(el);
    // Out of sight (another tab, scrolled away): the view can rest.
    const io = new IntersectionObserver((es) => send("visible", es.some((e) => e.isIntersecting)));
    io.observe(el);
    Object.assign(pluginHost.open.get(vid), { ro, io, repaint: () => send("resize", size()) });
  }, 0);
  const pt = (e) => {
    const r = canvas.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top, buttons: e.buttons, button: e.button, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey, meta: e.metaKey };
  };
  // Hover moves: at most one a frame, always the latest (the last one must arrive).
  let hover = null;
  // The user acts here: this is the tab of its plugin Paw Agent's calls go to,
  // and a change Paw Agent made is no longer news.
  const used = () => {
    if (!S.plugin) return;
    S.plugin.usedAt = Date.now();
    if (S.plugin.changedBy) { S.plugin.changedBy = null; inPane(S, () => renderPluginHead(S)); }
  };
  canvas.addEventListener("pointerdown", used);
  canvas.addEventListener("keydown", used);
  for (const type of ["pointerdown", "pointermove", "pointerup", "pointerleave", "dblclick"]) {
    canvas.addEventListener(type, (e) => {
      if (type === "pointerdown") canvas.setPointerCapture?.(e.pointerId);
      if (type === "pointermove" && !e.buttons) {
        if (!hover) setTimeout(() => { if (hover) send("pointer", hover); hover = null; }, 16);
        hover = { type, ...pt(e) };
        return;
      }
      hover = null;
      send("pointer", { type, ...pt(e) });
    });
  }
  canvas.addEventListener("wheel", (e) => { e.preventDefault(); send("wheel", { dx: e.deltaX, dy: e.deltaY, ...pt(e) }); }, { passive: false });
  // A trackpad's pinch (WebKit's gesture events; elsewhere a wheel with ctrl).
  for (const type of ["gesturestart", "gesturechange", "gestureend"]) {
    canvas.addEventListener(type, (e) => { e.preventDefault(); send("gesture", { type: type.slice(7), scale: e.scale ?? 1, ...pt(e) }); });
  }
  if (kind === "tab") {
    // Keys go to the view while it has focus (a click gives it focus); the
    // window's shortcuts (with ⌘ or ⌃) stay the window's.
    canvas.tabIndex = 0;
    canvas.addEventListener("pointerdown", () => canvas.focus());
    // A right-click (or ⌃-click): the view's own menu, if it has one.
    canvas.addEventListener("contextmenu", (e) => { e.preventDefault(); canvas.focus(); send("pointer", { type: "contextmenu", ...pt(e) }); });
    canvas.addEventListener("keydown", (e) => {
      // ⌘ (Ctrl off macOS) with an arrow, [ ], C X V A I Z or ⌫: the view's,
      // not the window's (a file browser's up, back and forward, copy, cut,
      // paste, select all, get info, undo, move to the Trash).
      const mod = (IS_MAC ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && !e.altKey && !e.shiftKey && /^(Arrow(Up|Down|Left|Right)|\[|\]|[cxvaiz]|Backspace|Delete)$/i.test(e.key);
      if (((e.metaKey || e.ctrlKey) && !mod) || e.isComposing) return;
      if (mod || /^(Arrow|Page|Home$|End$| $)/.test(e.key)) e.preventDefault();
      send("key", { key: mod && e.key.length === 1 ? e.key.toLowerCase() : e.key, code: e.code, shift: e.shiftKey, alt: e.altKey, mod });
    });
    // The Edit menu's Copy, Cut and Paste (macOS sends them to the focused
    // element instead of the keys): the same as ⌘C, ⌘X and ⌘V.
    for (const [type, key] of [["copy", "c"], ["cut", "x"], ["paste", "v"]]) {
      canvas.addEventListener(type, (e) => { e.preventDefault(); send("key", { key, code: `Key${key.toUpperCase()}`, shift: false, alt: false, mod: true }); });
    }
  }
  return el;
}

// WebKit may let go of what a worker drew on its canvas while the window is
// hidden or covered, and a view draws again only when something changes: so
// when the window is back, every canvas view draws again (a resize to the
// size it has, which every view answers by drawing).
function repaintPluginViews() {
  for (const o of pluginHost.open.values()) o.repaint?.();
}
document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") repaintPluginViews(); });
window.addEventListener("focus", repaintPluginViews);

/** An image's bytes as an ImageBitmap, decoded here: a worker can't decode
 *  every format (SVG needs a document). An SVG is drawn sharper than its
 *  size (up to 4×, 4096 px), for zooming in; width and height are its own. */
/** An image's bytes as an ImageBitmap. An SVG is drawn up to 4× its size
 *  (4096 px at most); `thumb`: at most that many pixels on the long side. */
async function decodeImage(bytes, mime, thumb = 0) {
  const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    let width = img.naturalWidth, height = img.naturalHeight;
    if (mime !== "image/svg+xml" && !thumb) return { bitmap: await createImageBitmap(img), width, height };
    if (!width || !height) [width, height] = [300, 150]; // no size of its own: the web's default
    const k = thumb ? Math.min(mime === "image/svg+xml" ? 4 : 1, thumb / Math.max(width, height)) : Math.min(4, 4096 / Math.max(width, height));
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(width * k));
    c.height = Math.max(1, Math.round(height * k));
    const g = c.getContext("2d");
    g.imageSmoothingQuality = "high";
    g.drawImage(img, 0, 0, c.width, c.height);
    return { bitmap: await createImageBitmap(c), width, height };
  } catch (e) {
    throw new Error(tx("The image couldn't be shown: {error}", { error: e?.message || tx("it can't be decoded") }));
  } finally {
    URL.revokeObjectURL(url);
  }
}

function closeBoardView(S) {
  const v = S?.view;
  if (!v) return;
  S.view = null;
  const o = pluginHost.open.get(v.vid);
  o?.ro?.disconnect();
  o?.io?.disconnect();
  pluginHost.open.delete(v.vid);
  const entry = pluginHost.plugins.get(v.pid);
  (o?.port ?? entry?.worker)?.postMessage({ type: "view-event", vid: v.vid, event: "close", data: null });
  v.el.remove();
  o?.frame?.remove();
}

/** A task changed: its open view and the plugins following tasks hear it. */
function pluginTaskChanged(T) {
  if (!T?.task) return;
  const now = Date.now();
  if (T.pluginTaskAt && now - T.pluginTaskAt < 250) {
    clearTimeout(T.pluginTaskTimer);
    T.pluginTaskTimer = setTimeout(() => pluginTaskChanged(T), 260);
    return;
  }
  T.pluginTaskAt = now;
  const info = pluginTask(T);
  if (T.view && !T.plugin) {
    const entry = pluginHost.plugins.get(T.view.pid);
    entry?.worker?.postMessage({ type: "view-event", vid: T.view.vid, event: "task", data: info });
  }
  pluginEvent("task", info);
}


// ---------- plugins' own tabs ----------
// A plugin can have tabs of its own (paw.tab, the "tabs" permission): a tab
// with no agent or shell, showing the plugin's canvas under a head with its
// title, a status and its buttons. What's typed in the tab's prompt goes to
// the plugin (slash commands still work), and so do files dropped on it. A
// tab like that can be shown in any pane of a split, like any tab, and is
// kept with the workspace: the state the plugin gives it (ctx.setState) comes
// back when Paw starts again.

/** The kind of tab a tab is, and the plugin it belongs to. */
const pluginTabView = (S) => pluginHost.tabViews.get(S?.plugin?.key);
const pluginTabPlugin = (S) => pluginHost.plugins.get(String(S?.plugin?.key ?? "").split("/")[0]);
const pluginTabName = (S) => pluginTabPlugin(S)?.manifest.name ?? String(S?.plugin?.key ?? "").split("/")[0];

function pluginTabLabel(S) {
  return S.plugin.title || pluginTabView(S)?.label || pluginTabName(S);
}
function pluginTabPlaceholder(S) {
  return S.plugin.placeholder || pluginTabView(S)?.placeholder || tx("Type for {plugin}… (/help for commands)", { plugin: pluginTabName(S) });
}

/** Open a plugin's tab (or a pane with it beside the focused one: split "right" or "down"). */
async function openPluginTab(key, { state = null, title = "", split = null, background = false, follows = null, file = null } = {}) {
  const from = focusedS();
  // A folder view shows the folder of the tab it's opened from (or of the
  // tab that one shows).
  if (!follows && pluginHost.tabViews.get(key)?.folders) follows = from?.plugin ? from.plugin.follows ?? null : from?.pawId ?? null;
  const opts = { plugin: { key, state: state ?? null, title, ...(follows ? { follows } : {}), ...(file ? { file } : {}) }, cwd: from?.cwd, background: background && !split };
  if (split && focusedPane) return splitPane(split === "down" ? "column" : "row", () => newSession(from?.agent.id, opts));
  return newSession(from?.agent.id, opts);
}

/** The plugin tab that shows this kind of file (its `files`), if one is running. */
function pluginTabForFile(mime) {
  for (const [key, v] of pluginHost.tabViews) {
    if (!pluginHost.plugins.get(v.id)?.worker) continue;
    if (v.files.some((f) => f === mime || (f.endsWith("/*") && String(mime).startsWith(f.slice(0, -1))))) return { key, ...v };
  }
  return null;
}

// ---------- opening a file: /open and plugins' paw.files.open ----------

/** What open_probe found, opened: an image in the plugin tab that shows
 *  images, a text file in the one that edits text (else the terminal's
 *  editor), anything else in its app. */
async function openProbed(S, p) {
  const name = p.path.replace(/[?#].*$/, "").split("/").filter(Boolean).pop() || p.path;
  const viewer = p.kind === "image" ? pluginTabForFile(p.mime) : p.kind === "url" ? pluginTabForFile("image/*") : null;
  if (viewer && S) return showInPlugin(S, viewer, { source: p.path, ...(p.mime ? { mime: p.mime } : {}) }, name);
  if (p.kind === "url") return invoke("open_url", { url: p.path });
  if (p.kind === "image") return invoke("open_image_externally", { source: p.path, cwd: null });
  if (p.kind === "text" && S) return (await openTextFile(S, p.path)) || editInTerminal(S, p.path);
  return invoke("open_path", { path: p.path, cwd: null });
}

/** A text file in the plugin tab that edits text (its files: text/*): the tab
 *  showing it already, else a new one, beside the editor tabs on screen (or in
 *  a new pane on the right). False when no such plugin is on. */
async function openTextFile(S, path) {
  const v = pluginTabForFile("text/plain");
  if (!v) return false;
  const shown = [...sessions.values()].find((T) => T.plugin?.key === v.key && T.plugin.file === path);
  const name = path.split("/").filter(Boolean).pop() || path;
  if (shown) {
    if (paneOf(shown)) { focusPane(paneOf(shown)); select(shown.sid); } else await splitPane("row", () => select(shown.sid));
    return true;
  }
  const P = [...panes.values()].find((P) => sessions.get(P.sid)?.plugin?.key === v.key);
  if (P) {
    focusPane(P, false);
    await openPluginTab(v.key, { title: name, file: path });
  } else {
    await openPluginTab(v.key, { title: name, file: path, split: "right" });
  }
  return true;
}

// ---------- folder views: a tab's folder, as files ----------
// A plugin tab that shows folders (paw.tab's folders, the File Browser) is
// the view of one tab's folder: the tab it was opened from (plugin.follows).
// It shows that folder, follows it when it changes (cd, /cd), and is listed
// again when a command or the agent's turn there ends. A folder clicked in
// it is a cd in that tab.

/** The tab a folder view shows the folder of (null: none, or it's closed). */
function followedTab(T) {
  const id = T?.plugin?.follows;
  return id ? [...sessions.values()].find((S) => S.pawId === id && !S.plugin) ?? null : null;
}

/** A folder view's state: the folder its tab is in now. One without a tab
 *  (it closed, or the view is from before views followed tabs) would show a
 *  folder no tab is in: it closes. */
function syncFolderView(T) {
  const S = followedTab(T);
  if (!S) {
    if (pluginHost.tabViews.get(T.plugin?.key)?.folders) setTimeout(() => { if (sessions.has(T.sid)) closeSession(T.sid); }, 0);
    return null;
  }
  if (T.plugin.state?.folder !== S.cwd) { T.plugin.state = { ...(T.plugin.state ?? {}), folder: S.cwd }; saveWorkspaceSoon(); }
  // Its own folder too: what its status bar shows, and where its paths start.
  if (T.cwd !== S.cwd) { T.cwd = S.cwd; refresh(T); }
  return S;
}

/** S's folder changed, or what's in it may have (a command, the agent's turn
 *  ended): the folder views of it show it (again). */
function folderViewsShow(S) {
  if (!S || S.plugin) return;
  for (const T of sessions.values()) {
    if (T.plugin?.follows !== S.pawId) continue;
    syncFolderView(T);
    pluginTabSend(T, "open", { folder: S.cwd });
  }
}

/** A folder view's cd: in the tab it shows, as if typed there. */
async function folderViewCd(T, path) {
  const S = followedTab(T);
  if (!S) throw new Error(tx("The tab whose folder this shows is closed."));
  if (!path.startsWith("/")) throw new Error("a full path, please");
  if (S.shellBusy) throw new Error(tx("A command is still running in {tab}.", { tab: tabLabel(S) }));
  await runShell(S, `cd ${shq(path)}`);
  return true;
}

/** /open: the File Browser beside this tab, showing its folder (its own,
 *  if it has one already); without one, the folder in Finder. */
async function openFolderView(S) {
  const v = pluginTabForFolder();
  if (!v) {
    try {
      await invoke("open_path", { path: S.cwd, cwd: null });
      sys(S, tx("opened {path} in its app", { path: tildify(S.cwd) }));
    } catch (e) { sys(S, `✗ ${e}`); }
    return;
  }
  const from = focusedPane;
  const T = [...sessions.values()].find((T) => T.plugin?.key === v.key && T.plugin.follows === S.pawId);
  const name = S.cwd.split("/").filter(Boolean).pop() || S.cwd;
  if (T) {
    folderViewsShow(S);
    if (!paneOf(T)) await splitPane("row", () => select(T.sid));
  } else {
    await openPluginTab(v.key, { state: { folder: S.cwd }, title: name, split: "right", follows: S.pawId });
  }
  if (from && panes.has(from.id) && focusedPane !== from) focusPane(from);
}

/** The plugin tab that shows folders (its `folders`), if one is running. */
function pluginTabForFolder() {
  for (const [key, v] of pluginHost.tabViews) {
    if (v.folders && pluginHost.plugins.get(v.id)?.worker) return { key, ...v };
  }
  return null;
}

// ---------- plugin tools: Paw Agent and what's open in its window ----------
// A plugin from the official catalog may offer Paw Agent tools (plugin.json's
// tools; docs/plugin-tools.md). A tab's Paw Agent gets the tools of every
// running plugin, answered by that plugin's tabs in Paw's window, and Paw's
// own window tools (paw__window, paw__open, paw__close): what's open where,
// and opening and closing plugin tabs. The daemon sends each call here
// (paw:plugin_call); Paw or the plugin's tab answers it (ctx.tool).

/** The plugin tabs in the window that can answer tools, by plugin: those on
 *  screen or following S first, then the one used last. */
function pluginTabsIn(S) {
  const out = new Map();
  if (!S || S.plugin) return out;
  const near = (T) => (T.plugin.follows === S.pawId || paneOf(T) ? 1 : 0);
  for (const T of sessions.values()) {
    const entry = T.plugin && pluginHost.plugins.get(pluginTabView(T)?.id);
    if (!entry?.worker || !entry.tools.length) continue;
    if (!out.has(entry.manifest.id)) out.set(entry.manifest.id, []);
    out.get(entry.manifest.id).push(T);
  }
  for (const list of out.values()) list.sort((a, b) => near(b) - near(a) || (b.plugin.usedAt ?? 0) - (a.plugin.usedAt ?? 0));
  return out;
}

// Paw's own tools, under the reserved name "paw" (no plugin may have it).
// For Paw Agent, so in English, like its other tools.
const WINDOW_TOOLS = [
  { name: "window", changes: false, input: { type: "object", properties: {} },
    description: "What's open in Paw's window right now: its panes (where each is on screen), every tab (agent tabs like yours, and plugin tabs such as the File Browser, an Image tab or the Editor), what each plugin tab shows, and the plugin tools each one answers. Your own tab is marked you: true." },
  { name: "open", changes: true,
    input: { type: "object", properties: {
      path: { type: "string", description: "A file to show beside your tab: an image opens in the Image tab, a text file in the Editor. A full path, or relative to your tab's folder." },
      tab: { type: "string", description: "A tab's id from paw__window: puts that tab on screen beside yours (it stays where it is if it's on screen already)." },
      file_browser: { type: "boolean", description: "true: your tab's File Browser, beside your tab, showing your tab's folder." },
    } },
    description: "Open something in Paw's window, beside your tab: a file (path), a tab that's open but not on screen (tab), or your tab's File Browser (file_browser). Give one of them. It answers with the tab that shows it." },
  { name: "close", changes: true,
    input: { type: "object", properties: { tab: { type: "string", description: "The tab's id from paw__window." } }, required: ["tab"] },
    description: "Close a plugin tab in Paw's window (a File Browser, an Image tab, an Editor…) by its id from paw__window. Files stay as they are. It doesn't close agent tabs, nor a tab with unsaved changes (ask the user to save or close it)." },
];
const WINDOW_SKILL = `Paw's window is what the user looks at: panes side by side or stacked, each showing one tab, and more tabs in the tab bar. When the user refers to something in it ("the file browser", "the image on the right", "the editor", "beside you", "the other agent"), call paw__window first: it says which tabs are where, what each shows, and their ids.

- Plugin tools act on one tab of their plugin. Pass \`tab\` (an id from paw__window) when the window has several tabs of that plugin, or when the user means a particular one; without it the call goes to one on screen, the one the user used last.
- paw__open shows a file beside your tab (an image in the Image tab, a text file in the Editor), a tab that's open elsewhere, or your File Browser. paw__close closes a plugin tab. Open and close only what the user asks for.
- To move a File Browser to another folder use its own tools; it shows the folder of the tab it follows, so that tab changes folder too.
- Agent tabs are listed so you know what else is going on; you can't act in them or read their conversations.`;

/** The plugin tools for S's next turn, and what each plugin says about them. */
function pluginToolsFor(S) {
  const tools = [], skills = [];
  if (!S || S.plugin) return { tools, skills };
  for (const t of WINDOW_TOOLS) tools.push({ name: `paw__${t.name}`, plugin: "Paw", description: t.description, input: t.input, changes: t.changes });
  skills.push({ plugin: "Paw", text: WINDOW_SKILL });
  for (const [id, entry] of pluginHost.plugins) {
    if (!entry.worker || !entry.tools?.length) continue;
    const plugin = entry.manifest.name || id;
    for (const t of entry.tools) tools.push({ name: `${id}__${t.name}`, plugin, description: t.description, input: withTabArg(t.input), changes: !!t.changes });
    if (entry.skill) skills.push({ plugin, text: entry.skill });
  }
  return { tools, skills };
}

/** A plugin tool's input, with Paw's `tab`: which of the plugin's tabs answers. */
function withTabArg(input) {
  const base = input && typeof input === "object" && !Array.isArray(input) ? input : { type: "object", properties: {} };
  if (base.properties?.tab) return base;
  const tab = { type: "string", description: "Which of the plugin's tabs answers: an id from paw__window. Leave it out for the one on screen the user used last." };
  return { ...base, type: "object", properties: { ...(base.properties ?? {}), tab } };
}

/** Tell S's Paw Agent which plugin tools it has this turn. */
async function sendPluginTools(S) {
  if (S.proc == null || S.plugin) return;
  const { tools, skills } = pluginToolsFor(S);
  await invoke("paw_agent_plugins", { id: S.proc, tools, skills }).catch((e) => console.warn("plugin tools:", e));
}

/** Paw Agent calls a plugin tool: Paw answers its own, a plugin's tab the rest. */
function pluginToolCall(c) {
  const S = sessions.get(procToSid.get(c?.id));
  if (!S || S.proc !== c.id) return;
  // An old call (a window that came back): Paw Agent has given up on it.
  if (!c.ts || Date.now() - c.ts > 25000) return;
  // What Paw Agent gets back is for it to read (English, like its tools' answers).
  const answer = (ok, text) => invoke("paw_agent_plugin_result", { id: c.id, request: c.request, ok, text: String(text).slice(0, 64 * 1024) }).catch(() => {});
  const [pid, name] = String(c.tool ?? "").split("__");
  const args = c.args && typeof c.args === "object" && !Array.isArray(c.args) ? { ...c.args } : {};
  if (pid === "paw") {
    windowToolCall(S, name, args).then((v) => answer(true, typeof v === "string" ? v : JSON.stringify(v)), (e) => answer(false, e?.message ?? e));
    return;
  }
  const want = args.tab == null ? null : String(args.tab);
  delete args.tab;
  const list = pluginTabsIn(S).get(pid) ?? [];
  const T = want ? list.find((t) => t.pawId === want) : list.find((t) => tabAnswers(t, name)) ?? list[0];
  const entry = pluginHost.plugins.get(pid);
  const spec = entry?.tools.find((t) => t.name === name);
  if (!spec || !entry.worker) return answer(false, "that plugin isn't on any more");
  if (!T) return answer(false, want ? `the window has no tab ${want} of this plugin (paw__window lists the tabs)` : "the window has no tab of this plugin open; paw__open can open one");
  if (!T.view) return answer(false, `its tab ${T.pawId} hasn't been on screen since Paw started; paw__open with that tab shows it, then it answers`);
  const call = pluginHost.seq++;
  const timer = setTimeout(() => {
    if (!pluginHost.toolCalls.delete(call)) return;
    answer(false, "it didn't answer in time");
  }, 20000);
  pluginHost.toolCalls.set(call, { T, spec, answer, timer, agent: S.agent?.name || "Paw Agent" });
  portOf(entry, T.view.vid).postMessage({ type: "tool-call", vid: T.view.vid, call, name, args });
}

/** Does plugin tab T answer this tool (ctx.tool)? Unknown until its view is
 *  open: then `unknown` (true: it may). */
function tabAnswers(T, name, unknown = false) {
  const tools = T.view && pluginHost.open.get(T.view.vid)?.tools;
  return tools ? tools.includes(name) : unknown;
}

// ---------- Paw's window tools ----------

/** The panes in the window, in reading order, with where each is. */
function windowPanes() {
  const order = [];
  const walk = (n) => (n.type === "pane" ? order.push(n.pane) : n.children.forEach(walk));
  if (layout) walk(layout);
  const box = $("panes")?.getBoundingClientRect();
  return order.filter((P) => panes.has(P.id)).map((P, i) => {
    const r = P.root.getBoundingClientRect();
    return { P, n: i + 1, where: box?.width ? paneWhere(r, box) : "" };
  });
}

/** Where a pane is in the window, in words: "left", "top right", "whole window"… */
function paneWhere(r, box) {
  const x0 = (r.left - box.left) / box.width, x1 = (r.right - box.left) / box.width;
  const y0 = (r.top - box.top) / box.height, y1 = (r.bottom - box.top) / box.height;
  const across = (a, b, lo, hi) => (b - a > 0.9 ? "" : b <= 0.55 ? lo : a >= 0.45 ? hi : "middle");
  const v = across(y0, y1, "top", "bottom"), h = across(x0, x1, "left", "right");
  return [v, h].filter(Boolean).join(" ").replace("middle middle", "middle") || "whole window";
}

/** A tab, as paw__window tells Paw Agent about it. */
function windowTab(T, S, paneN) {
  const out = { id: T.pawId, title: tabLabel(T) };
  if (T === S) out.you = true;
  if (paneN.has(T.sid)) out.pane = paneN.get(T.sid);
  if (focusedPane && focusedPane.sid === T.sid) out.focused = true;
  if (!T.plugin) {
    return { ...out, kind: "agent", agent: T.agent?.name ?? null, folder: T.cwd ?? null, working: isBusy(T), ...(T.nodeOf ? { factory_node: true } : {}) };
  }
  const v = pluginTabView(T);
  const entry = pluginHost.plugins.get(v?.id);
  const p = T.plugin;
  out.kind = "plugin";
  out.plugin = entry?.manifest.name ?? v?.id ?? p.key;
  if (v?.label) out.view = v.label;
  const shows = {};
  if (p.file) shows.file = p.file;
  if (v?.folders) { const F = followedTab(T); if (F) { shows.folder = F.cwd; out.follows = F.pawId; } }
  if (typeof p.state?.source === "string") shows.image = p.state.source;
  if (p.status) shows.status = p.status;
  if (Object.keys(shows).length) out.shows = shows;
  if (p.unsaved) out.unsaved = true;
  if (!entry?.worker) out.note = "its plugin isn't on";
  else if (entry.tools.length) {
    out.tools = entry.tools.filter((t) => tabAnswers(T, t.name, true)).map((t) => `${entry.manifest.id}__${t.name}`);
    if (!T.view) out.note = "not on screen since Paw started: paw__open with this tab shows it, then its tools answer";
  }
  return out;
}

/** paw__window: the panes and tabs, as Paw Agent in S sees them. */
function windowState(S) {
  const ps = windowPanes();
  const paneN = new Map(ps.filter((x) => x.P.sid != null).map((x) => [x.P.sid, x.n]));
  return {
    panes: ps.map(({ P, n, where }) => ({ pane: n, where, tab: sessions.get(P.sid)?.pawId ?? null })),
    tabs: openTabs.map((sid) => sessions.get(sid)).filter(Boolean).map((T) => windowTab(T, S, paneN)),
  };
}

const windowTabById = (id) => [...sessions.values()].find((T) => T.pawId === String(id ?? "")) ?? null;

/** A tab Paw Agent opened, as it gets told about it. */
function openedTab(S, T) {
  if (!T) return { opened: true };
  const ps = windowPanes();
  return windowTab(T, S, new Map(ps.filter((x) => x.P.sid != null).map((x) => [x.P.sid, x.n])));
}

/** Paw's window tools (paw__…), for Paw Agent in tab S. */
async function windowToolCall(S, name, args) {
  if (name === "window") return windowState(S);
  if (name === "close") return windowClose(S, args);
  if (name === "open") {
    // Beside the agent's tab: its pane splits (and the keys stay where they were).
    const from = focusedPane, mine = paneOf(S);
    if (mine && focusedPane !== mine) focusPane(mine, false);
    let T;
    try { T = await windowOpen(S, args); } finally { if (from && panes.has(from.id) && focusedPane !== from) focusPane(from, false); }
    // A view just opened says which tools it answers as it starts.
    await new Promise((r) => setTimeout(r, 150));
    return openedTab(S, T);
  }
  throw new Error(`Paw has no tool ${name}`);
}

async function windowOpen(S, { path, tab, file_browser } = {}) {
  if ([path, tab, file_browser].filter((x) => x != null && x !== false && x !== "").length !== 1) throw new Error("give one of path, tab or file_browser");
  if (tab != null) {
    const T = windowTabById(tab);
    if (!T) throw new Error(`no tab ${tab} in the window (paw__window lists them)`);
    if (T === S) throw new Error("that's your own tab");
    if (!paneOf(T)) await splitPane("row", () => select(T.sid));
    return T;
  }
  if (file_browser) {
    const v = pluginTabForFolder();
    if (!v) throw new Error("no File Browser plugin is on (Settings › Plugins)");
    await openFolderView(S);
    return [...sessions.values()].find((T) => T.plugin?.key === v.key && T.plugin.follows === S.pawId);
  }
  const p = await invoke("open_probe", { source: String(path), cwd: S.cwd ?? null });
  if (p.kind === "url") throw new Error("paw__open shows files from disk, not web addresses");
  if (p.kind === "folder") throw new Error(`${p.path} is a folder: a File Browser shows the folder of the tab it follows (file_browser: true opens yours; its own tools move it)`);
  if (p.kind === "image") {
    const v = pluginTabForFile(p.mime);
    if (!v) throw new Error("no plugin that shows images is on (Settings › Plugins)");
    const name = p.path.split("/").filter(Boolean).pop() || p.path;
    await showInPlugin(S, v, { source: p.path, ...(p.mime ? { mime: p.mime } : {}) }, name);
    return [...sessions.values()].find((T) => T.plugin?.key === v.key && paneOf(T)) ?? [...sessions.values()].find((T) => T.plugin?.key === v.key);
  }
  if (p.kind === "text") {
    if (!(await openTextFile(S, p.path))) throw new Error("no plugin that edits text is on (Settings › Plugins)");
    return [...sessions.values()].find((T) => T.plugin?.file === p.path);
  }
  throw new Error(`Paw has no tab that shows ${p.path} (only images and text files open here)`);
}

async function windowClose(S, { tab } = {}) {
  const T = windowTabById(tab);
  if (!T) throw new Error(`Not closed: no tab ${tab} in the window (paw__window lists them)`);
  if (!T.plugin) throw new Error(T === S ? "Not closed: that's your own tab, which only the user closes" : "Not closed: that's an agent tab, which only the user closes");
  if (T.plugin.unsaved) throw new Error("Not closed: it has unsaved changes. Ask the user to save or close it");
  await closeSession(T.sid);
  if (sessions.has(T.sid)) throw new Error("Not closed: it's still open");
  return { closed: T.pawId, title: tabLabel(T) };
}

/** A plugin tab in its pane: the head, and the plugin's canvas under it. */
function renderPluginTab(S, host) {
  host.classList.remove("hidden");
  $("task-split")?.classList.add("hidden");
  const v = pluginTabView(S);
  const el = v ? pluginViewElement(S, S.plugin.key, "tab") : null;
  const shown = `plugin|${S.sid}|${el ? S.view.vid : "none"}`;
  if (host.dataset.shown === shown && (!el || host.contains(el))) return renderPluginHead(S);
  host.dataset.shown = shown;
  if (!el) closeBoardView(S);
  S.view?.el.remove();
  host.innerHTML = `<div class="tk-head pt-head"></div><div class="pt-body"></div>`;
  const body = host.querySelector(".pt-body");
  if (el) { body.appendChild(el); placePages(); }
  else {
    const starting = pluginHost.loading || (pluginTabPlugin(S)?.worker && !pluginTabPlugin(S).error);
    body.innerHTML = `<div class="tk-empty">${starting
      ? `<span class="spin-ch">${SPIN[spinFrame % SPIN.length]}</span> ${tx("Starting {plugin}…", { plugin: esc(pluginTabName(S)) })}`
      : tx("This tab belongs to the plugin “{plugin}”, which isn't on. Settings › Plugins installs it or turns it on.", { plugin: esc(pluginTabName(S)) })}</div>`;
  }
  renderPluginHead(S);
}

// A button's icon: the plugin's SVG as a CSS mask (never as markup, so nothing
// in it runs), filled with the button's text color.
function actionIcon(svg) {
  if (!svg) return "";
  const url = "data:image/svg+xml," + encodeURIComponent(svg);
  return `<span class="pt-icon" style="--pt-icon:url(&quot;${esc(url)}&quot;)"></span>`;
}

function renderPluginHead(S) {
  const head = $("task-view")?.querySelector(".pt-head");
  if (!head || !S.plugin) return;
  const p = S.plugin;
  const html = `<span class="tk-title">${esc(tabLabel(S))}</span>` +
    (p.status ? `<span class="tk-state pt-status" title="${esc(p.status)}">${esc(p.status)}</span>` : "") +
    (p.changedBy ? `<span class="tk-state pt-agent" title="${esc(tx("{agent} changed what this tab shows. This note goes once you use the tab.", { agent: p.changedBy }))}">${esc(tx("changed by {agent}", { agent: p.changedBy }))}</span>` : "") +
    `<span class="grow"></span>` +
    (S.view ? (p.actions ?? []).map((a) => `<button type="button" class="tk-btn${a.primary ? " primary" : ""}${a.on ? " on" : ""}" data-pt-act="${esc(a.id)}"${a.title ? ` title="${esc(a.title)}"` : ""}${a.disabled ? " disabled" : ""}>${actionIcon(a.icon)}${a.label ? `<span>${esc(a.label)}</span>` : ""}</button>`).join("") : "");
  if (head.innerHTML === html) return;
  head.innerHTML = html;
  for (const b of head.querySelectorAll("[data-pt-act]")) {
    // The button doesn't keep the focus (it may be drawn again, and gone):
    // the tab's keys stay with its canvas.
    b.onmousedown = (e) => e.preventDefault();
    b.onclick = () => { pluginTabSend(S, "action", { id: b.dataset.ptAct }); if (pluginTabView(S)?.prompt === false) S.view?.el?.querySelector("canvas")?.focus(); };
  }
}

/** Tell a plugin tab's view something; false when it has none open. */
function pluginTabSend(S, event, data) {
  const entry = S?.view && pluginHost.plugins.get(S.view.pid);
  if (!entry?.worker) return false;
  const o = pluginHost.open.get(S.view.vid);
  if (o?.page && !o.opened) return false; // its page isn't ready yet
  portOf(entry, S.view.vid).postMessage({ type: "view-event", vid: S.view.vid, event, data });
  return true;
}

/** A line typed in a plugin tab's prompt (with the paths of what was attached). */
function pluginTabInput(S, text, atts = []) {
  const paths = atts.map((a) => a.path).filter(Boolean);
  if (!pluginTabSend(S, "input", { text, paths })) sys(S, tx("✗ {plugin} isn't running, so nothing here can take this.", { plugin: pluginTabName(S) }));
}

/** Files dropped on a plugin tab; `pos`: where (as Tauri gives it: see dropXY). */
function pluginTabDrop(S, paths, pos) {
  if (!pluginTabSend(S, "drop", { paths, ...pluginDropPoint(S, pos) })) sys(S, tx("✗ {plugin} isn't running, so nothing here can take this.", { plugin: pluginTabName(S) }));
}

/** Files dragged over a plugin tab (pos), or away from it (null): "dropover". */
function pluginTabDragOver(S, pos) {
  const at = pos ? pluginDropPoint(S, pos) : {};
  if (S.dragOver === !!pos && !pos) return;
  S.dragOver = !!pos;
  pluginTabSend(S, "dropover", pos ? at : { x: null, y: null });
}

/** A drop's position (see dropXY in app.js) on the tab's canvas. */
function pluginDropPoint(S, pos) {
  const c = pluginHost.open.get(S.view?.vid)?.frame ?? S.view?.el?.querySelector("canvas"), at = dropXY(pos);
  if (!c || !at) return {};
  const r = c.getBoundingClientRect();
  return { x: at.x - r.left, y: at.y - r.top };
}

// ---------- popups over a plugin's tab (paw.ui) ----------

/** A point on the tab's canvas, in the window (null when it isn't shown). */
function pluginCanvasPoint(S, x, y) {
  const c = S.view?.el?.querySelector("canvas");
  if (!c || !paneOf(S)) return null;
  const r = c.getBoundingClientRect();
  if (!r.width) return null;
  return { x: r.left + Math.max(0, Math.min(r.width, x)), y: r.top + Math.max(0, Math.min(r.height, y)), canvas: c };
}

/** paw.ui.menu: the window's context menu, at that point. */
function pluginMenu(at, raw) {
  const items = (Array.isArray(raw) ? raw : []).slice(0, 60).map((it) => it === "-" ? "-" : {
    id: String(it?.id ?? ""), label: String(it?.label ?? "").slice(0, 80), sub: it?.sub ? String(it.sub).slice(0, 24) : "",
    check: !!it?.check, disabled: !!it?.disabled,
  }).filter((it) => it === "-" || it.label);
  return new Promise((resolve) => {
    let picked = false;
    contextMenu(at.x, at.y, items.map((it) => it === "-" ? it : { ...it, run: () => { picked = true; resolve(it.id); } }), {
      onClose: () => setTimeout(() => { if (!picked) resolve(null); at.canvas.focus(); }, 0),
    });
  });
}

/** paw.ui.confirm: "Are you sure?" by that point, Yes or No (y / n, Return / Esc). */
function pluginConfirm(at, { question, detail, yes }) {
  document.querySelector(".plugin-pop")?.dispatchEvent(new Event("cancel"));
  const box = div("plugin-pop menu");
  box.setAttribute("role", "alertdialog");
  box.innerHTML = `<div class="pp-q"><b>${esc(tx("Are you sure?"))}</b> ${esc(String(question).slice(0, 300))}</div>` +
    (detail ? `<div class="pp-detail">${esc(String(detail).slice(0, 400))}</div>` : "") +
    `<div class="pp-acts"><button type="button" class="tk-btn" data-no>${esc(tx("No"))}</button><button type="button" class="tk-btn danger" data-yes>${esc(String(yes || "").slice(0, 40) || tx("Yes"))}</button></div>`;
  document.body.appendChild(box);
  const w = box.offsetWidth, h = box.offsetHeight;
  box.style.left = `${Math.max(8, Math.min(window.innerWidth - w - 8, at.x))}px`;
  box.style.top = `${Math.max(8, Math.min(window.innerHeight - h - 8, at.y))}px`;
  return new Promise((resolve) => {
    const done = (v) => {
      box.remove();
      document.removeEventListener("keydown", onKey, true);
      document.removeEventListener("mousedown", onDown, true);
      at.canvas.focus();
      resolve(v);
    };
    const onKey = (e) => {
      const k = e.key.toLowerCase();
      if (k === "escape" || k === "n") { e.preventDefault(); e.stopPropagation(); done(false); }
      else if (k === "enter" || k === "y") { e.preventDefault(); e.stopPropagation(); done(true); }
    };
    const onDown = (e) => { if (!box.contains(e.target)) done(false); };
    box.addEventListener("cancel", () => done(false));
    box.querySelector("[data-yes]").onclick = () => done(true);
    box.querySelector("[data-no]").onclick = () => done(false);
    document.addEventListener("keydown", onKey, true);
    document.addEventListener("mousedown", onDown, true);
    box.querySelector("[data-yes]").focus();
  });
}

/** Paw's own dialog in the middle of the window (not a plugin's): a question,
 *  and with field: a password field. html: more under the text, escaped by the
 *  caller; danger: Yes destroys something, so Return alone doesn't say it.
 *  Resolves to true / the text, or null. */
function pawDialog({ head, text, detail = "", field = false, yes = tx("Allow"), no = tx("Cancel"), html = "", danger = false }) {
  const back = div("paw-dialog-back");
  const box = div(`plugin-pop menu paw-dialog${html ? " wide" : ""}`);
  box.setAttribute("role", "dialog");
  box.innerHTML = `<div class="pp-q"><b>${esc(head)}</b></div><div class="pp-text">${esc(text)}</div>` +
    (field ? `<input class="pd-field" type="password" autocomplete="off" spellcheck="false">` : "") +
    (detail ? `<div class="pp-detail">${esc(detail)}</div>` : "") + html +
    `<div class="pp-acts"><button type="button" class="tk-btn" data-no>${esc(no)}</button><button type="button" class="tk-btn ${danger ? "danger" : "primary"}" data-yes>${esc(yes)}</button></div>`;
  back.appendChild(box);
  document.body.appendChild(back);
  const input = box.querySelector(".pd-field");
  return new Promise((resolve) => {
    const done = (ok) => {
      const v = ok ? (field ? input.value.trim() || null : true) : null;
      if (ok && field && !v) return input.focus();
      back.remove();
      document.removeEventListener("keydown", onKey, true);
      resolve(v);
    };
    const onKey = (e) => {
      // Only you answer: a page passes keys on (page-key), and Return would be a yes.
      if (!e.isTrusted) return;
      if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); done(false); }
      else if (e.key === "Enter" && !danger) { e.preventDefault(); e.stopPropagation(); done(true); }
    };
    box.querySelector("[data-yes]").onclick = () => done(true);
    box.querySelector("[data-no]").onclick = () => done(false);
    document.addEventListener("keydown", onKey, true);
    (input || box.querySelector("[data-no]")).focus();
  });
}

/** May this plugin connect to this origin? Asked once per origin at a time. */
const originAsks = new Map();
function pluginApproveOrigin(entry, origin) {
  const key = `${entry.manifest.id} ${origin}`;
  if (!originAsks.has(key)) {
    originAsks.set(key, (async () => {
      const ok = await pawDialog({
        head: entry.manifest.name,
        text: tx("{name} wants to connect to {host}.", { name: entry.manifest.name, host: origin }),
        detail: tx("Allow it only if you set it up to. Settings › Plugins can take it back."),
      });
      if (ok) await invoke("plugin_http_allow", { id: entry.manifest.id, url: origin });
      return !!ok;
    })().finally(() => originAsks.delete(key)));
  }
  return originAsks.get(key);
}

/** paw.ui.input: a text field over the canvas (a name being edited in place). */
function pluginInput(S, at, { width, height, value, select, align }) {
  document.querySelector(".plugin-field")?.blur();
  const host = S.view.el;
  const r = host.getBoundingClientRect();
  const f = document.createElement("input");
  f.className = "plugin-field";
  f.spellcheck = false;
  f.value = String(value).slice(0, 1000);
  f.style.cssText = `left:${at.x - r.left}px;top:${at.y - r.top}px;width:${Math.max(40, Math.min(r.width, width))}px;height:${Math.max(16, Math.min(60, height))}px;text-align:${align}`;
  host.appendChild(f);
  f.focus();
  if (select) f.setSelectionRange(Math.max(0, select[0] | 0), Math.max(0, select[1] | 0)); else f.select();
  return new Promise((resolve) => {
    let over = false;
    const done = (v) => { if (over) return; over = true; f.remove(); at.canvas.focus(); resolve(v); };
    f.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); done(f.value); }
      else if (e.key === "Escape") { e.preventDefault(); done(null); }
    });
    f.addEventListener("blur", () => done(f.value));
  });
}

/** ⌘+ / ⌘− / ⌘0 in a plugin tab: its zoom, not the font's. */
function pluginZoomKey(k) {
  const S = curS();
  return !!S?.plugin && pluginTabSend(S, "zoom", { dir: k === "+" ? 1 : k === "-" ? -1 : 0 });
}

/** The new-tab menu's entries for plugin tabs (⌥-click: beside the tab, in a split). */
function pluginMenuItems(menu) {
  const list = [...pluginHost.tabViews.entries()].filter(([, v]) => v.menu && pluginHost.plugins.get(v.id)?.worker);
  for (const [key, v] of list) {
    const b = document.createElement("button");
    b.className = "menu-item";
    b.title = tx("{key}-click to open it beside this tab, in a split", { key: keyText("⌥") });
    b.innerHTML = `<span class="mini-avatar ghost">▣</span><span class="mi-name">${esc(v.label)}</span><span class="mi-sub">${esc(pluginHost.plugins.get(v.id)?.manifest.name ?? v.id)}</span>`;
    b.onclick = (e) => { closeMenu(); openPluginTab(key, { split: e.altKey ? "right" : null }); };
    menu.appendChild(b);
  }
  if (list.length) menu.appendChild(div("menu-sep"));
}

/** A plugin tab from the saved workspace: no agent or shell, the plugin's state back. */
async function restorePluginTab(t) {
  const agent = defaultAgent() ?? settings.agents.find(isPaw);
  if (!agent || typeof t.plugin?.key !== "string") return null;
  let cwd = t.cwd;
  try { cwd = await invoke("resolve_dir", { path: cwd, base: homeDir }); } catch { cwd = homeDir; }
  const S = {
    sid: nextSid++, pawId: t.id ?? newPawId(), createdAt: Date.now(), agent: structuredClone(agent), mode: sessionMode(agent), cwd,
    model: t.model ?? "", approval: defaultApproval(agent), proc: null, info: null, lines: [], busy: false,
    history: t.history ?? [], histIdx: (t.history ?? []).length, draft: "", unread: 0, shell: null, shellBusy: false, inputMode: "agent",
    plugin: { key: t.plugin.key, state: t.plugin.state ?? null, title: String(t.plugin.title ?? ""), ...(typeof t.plugin.follows === "string" ? { follows: t.plugin.follows } : {}), ...(typeof t.plugin.file === "string" && t.plugin.file.startsWith("/") ? { file: t.plugin.file } : {}) },
    ...(t.title ? { title: t.title } : {}),
  };
  if (t.group) S.group = t.group;
  sessions.set(S.sid, S);
  openTabs.push(S.sid);
  return S;
}

// ---------- changing a Kubernetes cluster (paw.kube) ----------

/** The lines of two texts, side by side as one: [" " | "-" | "+", line]. */
function lineDiff(before, after) {
  const a = before ? before.replace(/\n$/, "").split("\n") : [], b = after ? after.replace(/\n$/, "").split("\n") : [];
  let from = 0, end = 0;
  while (from < a.length && from < b.length && a[from] === b[from]) from++;
  while (end < a.length - from && end < b.length - from && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const x = a.slice(from, a.length - end), y = b.slice(from, b.length - end), mid = [];
  if (x.length * y.length > 4e6) mid.push(...x.map((l) => ["-", l]), ...y.map((l) => ["+", l]));
  else {
    // The longest lines both have, in order.
    const w = y.length + 1, len = new Uint32Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) len[i * w + j] = x[i] === y[j] ? len[(i + 1) * w + j + 1] + 1 : Math.max(len[(i + 1) * w + j], len[i * w + j + 1]);
    let i = 0, j = 0;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) { mid.push([" ", x[i++]]); j++; }
      else if (i < x.length && (j === y.length || len[(i + 1) * w + j] >= len[i * w + j + 1])) mid.push(["-", x[i++]]);
      else mid.push(["+", y[j++]]);
    }
  }
  return [...a.slice(0, from).map((l) => [" ", l]), ...mid, ...a.slice(a.length - end).map((l) => [" ", l])];
}

/** A diff's changed lines with three around them, as HTML. */
function diffHtml(before, after) {
  const l = lineDiff(before, after), near = new Uint8Array(l.length);
  l.forEach(([s], i) => { if (s !== " ") near.fill(1, Math.max(0, i - 3), i + 4); });
  let out = "", gap = false;
  l.forEach(([s, text], i) => {
    if (!near[i]) { gap = true; return; }
    if (gap) out += `<span class="kd-gap">⋯</span>`;
    gap = false;
    out += `<span class="${s === "+" ? "kd-add" : s === "-" ? "kd-del" : "kd-same"}">${esc(`${s} ${text}`)}</span>`;
  });
  return `<pre class="kd-diff">${out}</pre>`;
}

/** What else goes when this kind is deleted (kubectl's names). */
const KUBE_LOSES = {
  namespace: tx("Everything in this namespace is deleted with it."),
  "customresourcedefinition.apiextensions.k8s.io": tx("Every resource of this kind is deleted with it."),
  persistentvolumeclaim: tx("The data on it may be lost."),
  persistentvolume: tx("The data on it may be lost."),
};

let kubeAsking = false;
/** A plugin wants to change the cluster: Paw finds out what that would do,
 *  shows it, and does it only after a yes. */
async function kubeChange(entry, op, o) {
  if (kubeAsking) throw new Error(tx("Paw is asking about another change already."));
  kubeAsking = true;
  try {
    const text = (k) => String(o[k] ?? "");
    const args = { op, context: text("context"), kind: text("kind"), namespace: text("namespace"), name: text("name"), yaml: text("yaml"), replicas: o.replicas == null ? null : Number(o.replicas),
      items: (Array.isArray(o.items) ? o.items : []).map((i) => ({ kind: String(i?.kind ?? ""), namespace: String(i?.namespace ?? ""), name: String(i?.name ?? "") })) };
    const plan = await invoke("kube_plan", args);
    const items = plan.items ?? [];
    if (!items.length) throw new Error(tx("There's nothing to change."));
    const changes = op === "apply" || op === "replace";
    if (changes && items.every((i) => i.what === "same")) return { done: false, same: true, context: plan.context };
    const what = items.length === 1 ? `${items[0].kind} ${items[0].name}` : tx("{n} resources", { n: items.length });
    const v = { what, context: plan.context, from: plan.from ?? "?", to: plan.to };
    const [head, yes] = {
      apply: [tx("Apply {what} to the cluster {context}?", v), tx("Apply")],
      replace: [tx("Change {what} in the cluster {context}?", v), tx("Save")],
      delete: [tx("Delete {what} from the cluster {context}?", v), tx("Delete")],
      scale: [tx("Scale {what} in the cluster {context} from {from} to {to} replicas?", v), tx("Scale")],
      restart: [tx("Restart {what} in the cluster {context}?", v), tx("Restart")],
    }[op];
    const badge = { new: tx("new"), changed: tx("changed"), same: tx("unchanged") };
    const list = items.map((i) => {
      const lost = op === "delete" ? KUBE_LOSES[i.kind] : "";
      return `<div class="kd-item"><b>${esc(i.kind)}</b> ${esc(i.namespace ? `${i.namespace} / ${i.name}` : i.name)}${i.what ? ` <span class="kd-what ${i.what}">${esc(badge[i.what])}</span>` : ""}${lost ? `<div class="kd-lost">${esc(lost)}</div>` : ""}</div>${changes && i.what !== "same" ? diffHtml(i.before, i.after) : ""}`;
    }).join("");
    const ok = await pawDialog({
      head, yes, danger: op === "delete",
      text: op === "delete" ? tx("This can't be undone.") : op === "restart" ? tx("Its pods are replaced by new ones, a few at a time.") : op === "scale" && plan.to === 0 ? tx("With 0 replicas nothing of it runs.") : "",
      detail: [plan.unchecked ? tx("The cluster couldn't check this beforehand: {error}", { error: plan.unchecked }) : "", tx("The plugin {name} asks for this.", { name: entry.manifest.name })].filter(Boolean).join("\n"),
      html: `<div class="kd-list">${list}</div>`,
    });
    if (!ok) return { done: false, context: plan.context };
    // As shown: this cluster, this namespace.
    const r = await invoke("kube_change", { ...args, context: plan.context, namespace: changes ? plan.namespace ?? "" : args.namespace });
    pluginLog(entry.manifest.id, `kubernetes ${op} in ${plan.context}: ${items.map((i) => `${i.kind} ${i.namespace ? `${i.namespace}/` : ""}${i.name}`).join(", ").slice(0, 400)}`);
    return { done: true, said: r.said, context: plan.context };
  } finally { kubeAsking = false; }
}
