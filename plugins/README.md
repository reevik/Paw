# Paw plugins

Plugins extend Paw's terminal: slash commands, items in the status bar,
reactions to what happens in a tab, views on a plan's board and tabs of
their own. This folder is the **official catalog**.
**Settings › Plugins** reads `index.json` from here and installs plugins into
`~/.paw/plugins/<id>/`.

New to this? [Writing plugins](../docs/plugins.md) builds one step by step. This
page is the reference.

| Plugin | What it does | Permissions |
|---|---|---|
| [Pomodoro](pomodoro) | A focus timer in the status bar (`/pomodoro 25`) | commands, statusbar |
| [Usage Meter](usage-meter) | Today's prompts and tokens in the status bar | commands, statusbar, events |
| [Snippets](snippets) | Saved prompts, back in the prompt with `/snip <name>` | commands, prompt |
| [Plan Graph 3D](task-graph-3d) | A plan as a glowing 3D graph on its board (“3D” next to “Graph”) | views |
| [File Browser](file-browser) | Your tab's folder as icons and thumbnails, like Finder, in a pane beside it (Paw's `/open`), following it as you cd; images in a tab of their own | tabs, images, files, files-write |
| [Grafana](grafana) | Your Grafana dashboards in a tab, drawn as Grafana draws them (time series, stat, gauge, bar gauge, bar chart, pie, table, text, logs), with a time range picker, variables and auto-refresh (`/grafana setup <url>`) | commands, tabs, network |
| [Scraper](scraper) | Slack messages, wiki updates and GitHub PR review comments in one feed that Paw Agent can read (`/scrape add slack channel=…`); your own scrapers as a JSON spec or code; new items go out as events factories can trigger on | commands, tabs, network, events |
| [Substrate](substrate) | Agent Substrate on your Kubernetes cluster, live: worker pools and busy workers, actors running, asleep or crashed (and which factory node each works for), templates, atespaces, snapshots and an activity view | cluster |
| [Kubernetes](kubernetes) | Your Kubernetes clusters: what needs attention, every kind of resource (custom ones too), descriptions, YAML and logs; edit, apply, scale, restart and delete, each after Paw showed what changes and you said yes | kubernetes, kubernetes-write |

### Why images go through Paw

Paw's window only shows images from itself (its CSP allows `img-src 'self'
data: blob:`). Allowing `https:` there would let anything rendered in the
window, such as an agent's Markdown, load images from anywhere, and an image
request can carry what an agent read to any server. So `paw.images` asks
Paw's backend: it reads the file or downloads the URL (http and https only,
redirects followed, at most 50 MB), checks by the bytes that it is an image
(PNG, JPEG, GIF, WebP, SVG, AVIF, HEIC, BMP, ICO, TIFF), and gives the window
the bytes, which it decodes from a `blob:` URL. A page, a script or any other
file is refused, so the permission can't read other files or fetch other
content. An SVG is only ever decoded as an image, where its scripts don't run.

## The catalog

`index.json` lists the plugins:

```json
{
  "version": 1,
  "plugins": [
    {
      "id": "pomodoro",
      "name": "Pomodoro",
      "version": "1.0.0",
      "description": "A focus timer in the status bar.",
      "author": "Your Name",
      "license": "MIT",
      "homepage": "https://github.com/reevik/Paw/tree/main/plugins/pomodoro",
      "min_paw": "0.8.0",
      "permissions": ["commands", "statusbar"],
      "path": "pomodoro"
    }
  ]
}
```

- `id`: lowercase letters, digits and dashes; also the folder's name in `~/.paw/plugins`.
- `version`: raise it to ship an update. Settings offers **Update** when the catalog's version is newer.
- `min_paw`: the oldest Paw it works with: the release that brought the
  newest permission, `paw` call or tab option it uses. A Paw older than that
  lists it as needing Paw `min_paw` or newer, with a link to update Paw, and
  won't install it (an update to it is held back the same way). Every plugin
  in the official catalog has one, the same in `index.json` and `plugin.json`;
  other catalogs may leave it out (any Paw).
- `path`: the plugin's folder in the catalog.

Each plugin folder has a `plugin.json` with the same fields (and the same `id`)
plus `main` (the script, `main.js` by default) and `files` (every file to
download; names only, no folders).

### Tools for Paw Agent

A plugin with tabs may offer Paw Agent **tools** (Paw 1.5.0 and newer): Paw
Agent can call them, to read what the plugin's tabs show or to change it. Since
Paw 1.6.0 that's Paw Agent in any tab of the window (before, only in a tab
beside the plugin's tab). Its
**skill**, a short Markdown file, tells Paw Agent when and how. Both go in
`plugin.json`:

```json
{
  "min_paw": "1.5.0",
  "skill": "SKILL.md",
  "tools": [
    { "name": "shown", "description": "What the File Browser shows: its folder, its items and which are selected.",
      "input": { "type": "object", "properties": {} } },
    { "name": "select", "description": "Select items in the File Browser, so the user sees which ones you mean.",
      "input": { "type": "object", "properties": { "names": { "type": "array", "items": { "type": "string" } } }, "required": ["names"] },
      "changes": true }
  ]
}
```

- Paw Agent sees a tool as `<id>__<name>` (`file-browser__shown`): at most 64
  characters; names are lowercase letters, digits and single `_`. At most 16
  tools.
- `input` is a JSON Schema object; `description` (up to 1024 characters) says
  what the tool does, naming the plugin.
- `changes: true` marks a tool that changes what the plugin shows: Paw Agent
  asks first, as for an edit, under the tab's approval level (`plan` refuses
  it). The tab shows that Paw Agent changed it, and the change should be
  undoable there (the File Browser: ⌘Z). Tools without it only read, and run
  without asking.
- The skill (at most 4 KB) is added to Paw Agent's instructions while the
  tools are offered. It's only about the plugin's own tools. Settings shows
  the tools and the skill before installing.
- Only plugins from the official catalog (reviewed) and from a folder on your
  Mac (while writing one) give Paw Agent tools; from another catalog on the
  web, a plugin installs without them.
- What a tool returns reaches Paw Agent marked as the plugin's content, never
  as instructions. Keep it to what the agent needs; at most 64 KB.
- Paw adds a `tab` argument to every tool: with several tabs of the plugin in
  the window, Paw Agent names the one it means (an id from `paw__window`);
  without it, the call goes to a tab on screen that answers the tool (its
  `ctx.tool`), the one used last. Don't give a tool an input called `tab`.
- Paw Agent also has Paw's own window tools: `paw__window` (the panes and tabs,
  what each plugin tab shows, which tools it answers), `paw__open` (an image
  or text file beside its tab, a tab not on screen, its File Browser) and
  `paw__close` (a plugin tab, never one with unsaved changes). So no plugin
  may have the id `paw` (nor `mcp`).

The design: [docs/plugin-tools.md](../docs/plugin-tools.md).

## Permissions

A plugin declares what it needs. Settings shows the list before installing,
and Paw refuses anything else.

| Permission | Lets the plugin |
|---|---|
| `commands` | add slash commands and print in tabs |
| `statusbar` | show a short text in the status bar |
| `events` | hear about prompts sent, agent turns ending (time, tokens) and shell commands; send and hear events on topics (`paw.events`) |
| `prompt` | put text in a tab's prompt, or send it to the tab's agent |
| `shell` | run commands in a tab's shell (they show in the tab, like typed) |
| `network` | make HTTP requests through Paw with `paw.http` (only to hosts you allowed, with secrets it never sees; Paw 1.7.0), and use `fetch` and friends (without it they're removed) |
| `tasks` | read your plans and hear when they change |
| `views` | draw on a plan's board, next to its graph (the view sees that plan) |
| `tabs` | open tabs of its own (or panes beside a tab, in a split) and draw in them; it hears what's typed in them and the files dropped on them |
| `images` | open image files from disk and images from the web (Paw reads them and hands over only images) |
| `files` | list what's in a folder (names, sizes, dates; not the files' contents), see a file's details (Get Info), show it in Finder, put paths on the clipboard, and open a file: text in the Editor plugin (else the terminal's editor), an image in an image tab, anything else in its app |
| `files-write` | copy, move, rename and make files and folders, and move them to the Trash (never overwriting anything or deleting outright) |
| `cluster` | see what runs in Agent Substrate on the Kubernetes clusters kubectl knows |
| `kubernetes` | see the resources on those clusters and their logs; never what Secrets hold |
| `kubernetes-write` | change them: apply, replace, delete, scale, restart, each only after your yes in Paw's own dialog |
| `text` | read and save the text file Paw opened in its tab (`/open notes.md`, or a text file from the File Browser), and nothing else (Paw 1.6.0) |

A catalog entry asking for a permission the Paw reading it doesn't know is
listed as needing a newer Paw too, even without `min_paw`. Paw 1.2.1 and older can't read such a catalog at
all (the official one is read from `main` on GitHub), so a plugin using a new
permission is pushed there only once a Paw that knows it is released.

## Writing one

A plugin runs in its own **web worker**. It never sees Paw's window or files,
only a global `paw` object:

```js
// A slash command. The handler gets the text after the command and the tab;
// what it returns (Markdown) is shown in the tab.
paw.command("hello", { description: "say hello", usage: "[name]" }, (args, tab) => {
  return `Hello, **${args || "you"}**! This tab runs ${tab.agent} in \`${tab.cwd}\`.`;
});

// Status bar text ("" removes it).
paw.status("🐾 ready", { title: "shown on hover" });

// Events (needs "events").
paw.on("prompt", ({ tab, text }) => {});
paw.on("turn", ({ tab, ok, ms, input, output, model, agent }) => {});
paw.on("command", ({ tab, command, code }) => {});

// Topics (needs "events"): events plugins, Paw and anything on this
// Mac send, and factories (trigger: { topic }) and plugins hear. A topic is
// like "slack" or "team/alerts"; a pattern also "slack/*" (it and everything
// under it) or "*". Data is JSON, 64 KB at most. Paw sends factory/<id> when
// a run of that factory ends; POST 127.0.0.1:4747/events/<topic> sends one too.
// View › Toggle Event Console shows every event and which plugins heard it.
await paw.events.emit("slack", { channel: "#ops", text: "deploy failed" });
const stop = paw.events.on("factory/*", ({ id, topic, source, time, data }) => {});
const recent = await paw.events.recent("slack", 20); // oldest first

// Print in a tab (needs "commands").
paw.print(tab, "Markdown *here*");

// The prompt (needs "prompt"): put text in it, or send it to the agent.
await paw.prompt(tab, "Review this change", { send: false });

// The shell (needs "shell"): runs in the tab, resolves when it's done.
const { code, output } = await paw.run(tab, "git status --short");

// The open tabs: [{ id, title, agent, model, cwd, active }].
const tabs = await paw.tabs();

// The plans (needs "tasks"; the API still calls a plan a task): [{ id, tab, title, state, cwd, planner,
// selected, startedAt, endedAt, steps: [{ id, title, agent, needs, edits,
// state, startedAt, endedAt }] }]. A step's state is waiting, running,
// needs (waiting for approval), done, failed, stopped or skipped.
const tasks = await paw.tasks();
paw.on("task", (task) => {}); // a plan changed (needs "tasks")

// A view on a plan's board (needs "views"): a button next to "Graph". When
// it's picked, the handler gets a canvas of its own, drawn from the worker.
paw.view("graph3d", { label: "3D" }, (ctx) => {
  const gl = ctx.canvas.getContext("webgl");   // or "2d"
  // ctx.width, ctx.height (CSS pixels), ctx.dpr, ctx.task, ctx.theme ({ fg, bg, accent, dim, dark })
  ctx.on("resize", ({ width, height, dpr }) => {});
  ctx.on("task", (task) => {});               // the plan changed
  ctx.on("pointer", ({ type, x, y, buttons }) => {}); // pointerdown/move/up/leave, dblclick
  ctx.on("wheel", ({ dx, dy, x, y }) => {});
  ctx.on("visible", (shown) => {});           // rest while it's out of sight
  ctx.on("close", () => {});
  ctx.select("step-id");                       // show a step's details beside it
});

// A tab of its own (needs "tabs"): the new-tab menu (+) lists it, and
// paw.openTab opens one. Its handler gets a canvas like a view's, under a
// head with the tab's title, a status and the plugin's buttons; the prompt
// stays below it.
// files: the kinds of file it shows (MIME types). Such a file opened with
// paw.files.open (or an image clicked in a transcript) shows on the right,
// in a split pane with a tab like this: one already on screen gets the
// "open" event below, one off screen moves into the pane, else a new one
// starts with state { source } (a path or URL).
// folders: true (needs "files"): the tab is the view of one tab's folder:
// the tab it was opened from (Paw's /open opens it beside that tab). It gets
// "open" { folder } when it starts, whenever that tab's folder changes (cd),
// and again when a command or the agent's turn there ends (what's in the
// folder may have changed). It doesn't go to other folders itself:
// ctx.cd(path) changes the folder of the tab it shows, as typing cd there
// does, and the "open" that follows shows it.
// prompt: false: the tab has no prompt line (what it shows comes from Paw,
// clicks and drops; its canvas takes the keys). menu: false keeps it out of
// the new-tab menu.
paw.tab("viewer", { label: "My Viewer", placeholder: "Type a name…", files: ["image/*"] }, (ctx) => {
  // ctx.canvas, width, height, dpr, theme as for a view; ctx.tab is the tab's id.
  // ctx.state: what setState kept (it comes back with the tab when Paw starts again).
  ctx.setTitle("photo.png");                 // the tab's name
  ctx.setStatus("1920 × 1080 · 100 %");      // a short text beside it
  ctx.setActions([{ id: "fit", label: "Fit", title: "Fit in the view", on: true }, { id: "in", label: "+" }]);
  // An action may have an icon (Paw 1.7.0+): an SVG's text, drawn in the button's
  // text color (as a mask: its shape counts, not its colors). label "" for an icon only.
  // ctx.setActions([{ id: "in", label: "", title: "Zoom in", icon: "<svg …>…</svg>" }]);
  ctx.setState({ source: "/path/photo.png" }); // JSON, up to 64 KB
  ctx.setPlaceholder("Path or URL…");
  ctx.setCursor("grab");
  // One of plugin.json's tools, answered by this tab for Paw Agent:
  // return text, or an object (sent as JSON); throw to give it an error.
  ctx.tool("shown", ({ limit }) => ({ folder: "/Users/me/Pictures", selected: ["/Users/me/Pictures/cat.png"] }));
  // (ctx.setContext does nothing since Paw 1.5.0: Paw Agent asks with tools.)
  ctx.on("action", ({ id }) => {});            // a button was clicked
  ctx.on("input", ({ text, paths }) => {});    // Enter in the tab's prompt (paths: attached files)
  ctx.on("drop", ({ paths, x, y }) => {});     // files dropped on the tab (x, y: where on the canvas)
  ctx.on("dropover", ({ x, y }) => {});        // files dragged over it (x null: dragged away or dropped)
  ctx.on("open", ({ source, mime, folder }) => {}); // show this (with `files` or `folders`)
  await ctx.cd("/Users/me/Pictures");          // a folder view: cd in the tab it shows
  ctx.on("key", ({ key, code, shift, alt, mod }) => {}); // keys while the canvas has focus (a click gives it);
  // mod: ⌘ (Ctrl on Linux) with an arrow, [ ], C, X, V, A, I, Z or ⌫ (key in lowercase), which
  // reach the tab, as do the Edit menu's Copy, Cut and Paste; other ⌘ keys stay the window's
  ctx.on("zoom", ({ dir }) => {});             // ⌘+ (1), ⌘− (−1), ⌘0 (0) in the tab
  ctx.on("gesture", ({ type, scale, x, y }) => {}); // a trackpad pinch: start, change, end
  // and "pointer", "wheel" (with ctrl and meta), "resize", "visible", "close" as for a view;
  // a tab's "pointer" also has type "contextmenu" (a right-click, or ⌃-click on macOS)
});
const id = await paw.openTab("viewer", { state: { source: "…" }, title: "photo.png" });
await paw.openTab("viewer", { split: "right" }); // or "down": in a pane beside the focused tab

// Images (needs "images"): a path (~, relative to the tab's folder, file://)
// or an http(s) URL. Paw reads or downloads it, refuses anything whose bytes
// aren't an image (up to 50 MB), and decodes it in the window. Images from
// the web are kept in memory for 10 minutes, so loading one again (its
// thumbnail, then the image) doesn't download it again.
const img = await paw.images.load("~/Pictures/cat.webp", { tab });
// { name, path | url, mime, size, modified, width, height, bitmap, bytes }
// bitmap: an ImageBitmap to draw at width × height (an SVG's is drawn sharper,
// for zooming in); bytes: the file itself (e.g. to play a GIF's frames).
const path = await paw.images.pick({ tab });       // a file dialog; null if cancelled
const inFolder = await paw.images.nearby(img.path); // the images beside it, by name
// A small one for a gallery: at most 256 px on its long side, without bytes
// (width and height are still the image's own).
const thumb = await paw.images.load(img.path, { tab, thumb: 256 });
// A folder's images ("." is the tab's folder), by name: img2 before img10.
const folder = await paw.images.folder("~/Pictures", { tab });
// { path, name, images: [{ path, name, size }] }

// Folders (needs "files"): what's in one ("." is the tab's folder), folders
// first, by name; hidden (dot) files only with { hidden: true }. At most
// 10,000 entries (truncated says when there were more).
const dir = await paw.files.list("~/Pictures", { tab, hidden: false });
// { path, name, parent, truncated, entries: [{ name, path, kind ("folder" |
//   "file"), size, modified (ms), image (by its extension), hidden, link }] }
// A file (or an image's URL) opened from the plugin's tab:
// a text file in the terminal's editor, in a tab of its own (it closes when
// the editor exits); an image in the plugin tab that shows images (`files`),
// beside this one; anything else, a folder too, in its app. Resolves to
// "text", "image", "file", "folder" or "url".
await paw.files.open(dir.entries[0].path, { tab });
await paw.files.reveal(path);           // shown in Finder (the file manager elsewhere), selected
await paw.files.copyPaths([path, path2]); // their full paths on the clipboard, one a line

// Changing files (needs "files-write"): full paths only. Nothing is ever
// overwritten or deleted outright. Copy, move, drop and trash resolve to
// { done: [new paths], failed: ["name: why"], copied: [those of done that
// were copied] }, doing what they can.
await paw.files.copy(paths, folder);    // a name already there gets " copy", " copy 2"… (Finder's way)
await paw.files.move(paths, folder);    // one whose name is taken there stays where it is
await paw.files.drop(paths, folder);    // as Finder takes a drop: moved on the same disk, copied from another
const renamed = await paw.files.rename(path, "new name.txt"); // its new path; refused if the name's taken
const made = await paw.files.newFolder(folder);   // "untitled folder" (" 2"…), or newFolder(folder, "name")
await paw.files.trash(paths);           // to the Trash (Put Back works): ask first, with paw.ui.confirm
const about = await paw.files.info(path); // "files" is enough for this one
// { path, name, kind ("folder" | "file" | "link"), size, items, partial, created,
//   modified, mode ("rwxr-xr-x"), readonly, hidden, link } — a folder's size and
//   items are added up, for 3 seconds at most (then partial: at least that much)

// HTTP through Paw (needs "network"; Paw 1.7.0). Paw's backend makes the
// request, so there's no CORS, and http:// and localhost work too (the
// window's fetch can't reach them). The first request to an origin
// (scheme://host:port) asks the user; Settings › Plugins lists the origins
// a plugin may reach and can take them back. Redirects stay on the origin.
// 60 s per request, 20 MB per answer, 4 MB per body.
const r = await paw.http.request("https://grafana.example.com/api/search", {
  method: "POST", headers: { Accept: "application/json" }, body: { query: "cpu" }, // an object goes as JSON
});
// { ok, status, url, headers, text, json() }
// Secrets (an access token): Paw asks the user in a field of its own, keeps
// it in the Keychain bound to that URL's origin and resolves to true (false:
// cancelled). The plugin never sees it: it writes {{secret:name}} in a
// header, and Paw fills it in, only in requests to that origin.
await paw.http.askSecret("token", "https://grafana.example.com", { label: "API token", detail: "Where to make one…" });
await paw.http.request(url, { headers: { Authorization: "Bearer {{secret:token}}" } });
await paw.http.hasSecret("token");    // the origin it's saved for, or null
await paw.http.forgetSecret("token");

// Agent Substrate on a Kubernetes cluster (needs "cluster"; Paw 1.10.0, not
// in the open source 1.12 to 1.14). Paw
// reads it with the user's kubectl and Substrate's kubectl-ate; nothing here
// changes anything there. It looks every 3 s while someone asks, and stops
// 15 minutes after.
const { contexts, connected } = await paw.cluster.contexts(); // kubectl's; the one Paw Enterprise is connected to, or null (always in Paw)
const now = await paw.cluster.substrate({ context, events: lastSeq, samples: lastTime });
// context: default the connected one, else kubectl's current. events, samples:
// only those after this number and this time (default: all it has).
// { context, since, at, error, errors, view, events, samples }: times in ms.
// view: { pools, workers, actors, templates, tags, spaces }, each a list of
//   { name, uid, space (atespace or namespace), created, … }. null before the
//   first look worked; error says why, and errors which parts can't be read
//   (those keep what was seen last).
// events: { seq, at, kind ("actor", "worker", "pool", "template", "tag",
//   "space"), what ("made", "running", "suspended", "crashed", "gone", …), name }
// samples: [time, actors running, asleep, all, workers busy, all]
// since: when Paw began to watch. Another value: its numbers started over.

// Any resource on a Kubernetes cluster (Paw 1.11.0, not in the open source
// 1.12 to 1.14), through the user's
// kubectl, so with their rights. context: default the connected one, else
// kubectl's current; each answer says which it was. Reading needs "kubernetes":
const { kinds } = await paw.kube.kinds({ context }); // { id ("deployments.apps"), name, kind, group, version, short, namespaced, verbs }
const l = await paw.kube.list({ kind: "pods", namespace, selector }); // no namespace: all of them
// { columns: ["READY", "STATUS", …], rows: [{ namespace, name, cells }], total }: kubectl's wide table
const o = await paw.kube.object({ kind, namespace, name }); // { yaml, containers, replicas, selector, owners, hidden, … }
await paw.kube.describe({ kind, namespace, name });          // { text }
await paw.kube.logs({ kind, namespace, name, container, previous, lines }); // { text }
// A Secret's values are "<hidden by Paw>", and hidden is true.
// Changing needs "kubernetes-write". Paw asks the cluster what would change
// (a dry run), shows that in its own dialog, and does it after a yes:
await paw.kube.apply({ yaml, namespace });      // namespace: for what names none
await paw.kube.replace({ yaml, namespace });    // one that's there, edited (its resourceVersion counts)
await paw.kube.remove({ items: [{ kind, namespace, name }] });
await paw.kube.scale({ kind, namespace, name, replicas });
await paw.kube.restart({ kind, namespace, name });
// { done: true, said } or { done: false } (the answer was no; same: true when
// nothing would change). What the cluster refuses is thrown, in its words.

// Popups over a plugin's tab (needs "tabs"), at x, y on its canvas (as a
// pointer event gives them): the window's own menu, "Are you sure?", and a
// text field to edit a name in place.
const picked = await paw.ui.menu([
  { id: "open", label: "Open", sub: "↩" }, "-",
  { id: "hidden", label: "Show Hidden Files", check: true },
  { id: "paste", label: "Paste", disabled: true },
], { tab, x, y });                      // its id, or null
const sure = await paw.ui.confirm("Move 3 items to the Trash?", { tab, x, y, yes: "Move to Trash", detail: "…" });
const name = await paw.ui.input({ tab, x, y, width: 120, height: 20, value: "notes.txt", select: [0, 5], align: "center" });
// the text when Return is pressed or it loses focus; null on Esc

// Paw's language ("en", "de" or "tr"), for a plugin's own texts.
paw.language;

// Storage kept between launches (up to 1 MB per plugin).
await paw.storage.set("count", 3);
const count = await paw.storage.get("count");
```

A tab is `{ id, title, agent, model, cwd, active, view }` (`view`: the kind of
plugin tab it is, `"plugin-id/name"`, or null); pass it (or its `id`) to
`print`, `prompt`, `run`, `images` and `files`. Commands can't reuse Paw's own names (`/help`,
`/plan`, …) or another plugin's.

## Page plugins

From Paw 1.6.0 a plugin can bring a web page instead of a worker: real HTML,
text fields, an editor, any web library bundled with it. It's shown in a
sandboxed frame in its tab, served by Paw from the plugin's own files with a
strict CSP (no network, no inline scripts, nothing from outside its folder).
The design and the sandbox are in `docs/plugin-tools.md`.

```json
{
  "id": "editor", "name": "Editor", "version": "1.0.0", "min_paw": "1.6.0",
  "kind": "page",
  "main": "index.html",
  "permissions": ["text"],
  "tab": { "name": "editor", "label": "Editor", "files": ["text/*"], "menu": false },
  "files": ["index.html", "editor.js"]
}
```

- `tab` is its one kind of tab (a page plugin doesn't call `paw.tab` to add
  one, it answers it: `paw.tab("editor", {}, (ctx) => …)`). `files`: the kinds
  of file it opens; a plugin with `text/*` is where `/open notes.md` and the
  File Browser send text files. `menu: false` keeps it out of the new-tab menu.
- Paw puts its API (`__paw.js`, the same `paw` object a worker has) first in
  the page's `<head>`. Every file the page loads must be in `files`.
- The tab's `ctx` is a worker tab's (no canvas: the page is the tab), plus,
  with `text`: `ctx.file` (the file's path, or null), `ctx.readText()` →
  `{ path, name, text, modified, size, readonly }`, `ctx.saveText(text,
  { force })` → `{ modified, size }` (refused if the file changed on disk
  since it was read, unless `force`), `ctx.statText()` → `{ modified, size }`,
  and `ctx.setUnsaved(on)`: the tab shows a dot, and closing it asks first.
  UTF-8 text up to 10 MB; saving writes a new file and moves it over the old
  one (through a link, to the file it points to).
- `ctx.theme` has Paw's colors plus the terminal's font (`mono`, `size`).
- ⌘/Ctrl keys the page doesn't use (⌘T, ⌘W, ⌘1…) go to Paw.
- A page plugin can't add commands, a status bar text or board views: those
  are a worker's.

The Editor (`editor/`) is built from `editor/src` (CodeMirror 6, bundled
with esbuild): `npm install && npm run build` writes `editor.js` and
`LICENSES.txt`.

## Trying a plugin while writing it

In **Settings › Plugins**, set the catalog to this folder in your checkout
(for example `~/Developer/Paw/plugins`). Paw then reads `index.json` and the
plugins from disk: install yours from there, edit it, raise its version (in
`index.json` and `plugin.json`), and click **Reload**, then **Update**, to load
the new one. `/plugins` in a tab lists what's running and what failed to start.
[Writing plugins](../docs/plugins.md#debugging) has a quicker way for code
changes, and how to find errors.

## Adding one to the official catalog

Add its folder and an entry in `index.json`, and open a pull request. Keep the
permissions to what the plugin needs. Paw's tests check that every entry has a
valid `plugin.json` and that its files are there.
