# Writing plugins

A plugin adds something to Paw: a slash command, a text in the status bar, a tab of its own, a view on a plan's board, tools for Paw Agent. It's a folder with a manifest and a JavaScript file. There's nothing to build and no SDK to install.

This guide builds one plugin from an empty folder, step by step, then covers what the example doesn't use, how to debug, and how to publish. Every call and option is in the [API reference](../plugins/README.md#writing-one).

- [How plugins work](#how-plugins-work)
- [Your first plugin](#your-first-plugin)
- [Changing it and trying again](#changing-it-and-trying-again)
- [Growing it: storage, status bar, a tab, agent tools](#growing-it)
- [More things a plugin can do](#more-things-a-plugin-can-do)
- [Page plugins: real HTML](#page-plugins-real-html)
- [Debugging](#debugging)
- [Limits](#limits)
- [Publishing](#publishing)

## How plugins work

There are two kinds:

| | Worker plugin (the default) | Page plugin (`"kind": "page"`) |
|---|---|---|
| Runs in | a web worker, shared by all its tabs in a window | a sandboxed frame, one for each of its tabs |
| Shows | Markdown in tabs, status bar text, drawings on a canvas | an HTML page |
| Can add | commands, status bar text, board views, several kinds of tab | one kind of tab |
| Good for | most things | editors, forms, anything that needs text fields or a web library |

Either way, your code sees a global `paw` object and nothing else of Paw's: not its window, not your files, not the network. Everything goes through `paw`, and each part of it needs a **permission** your manifest declares. You see the list before installing, and Paw refuses a call that isn't on it.

A worker has no `document` and no `window`. Timers, promises, `OffscreenCanvas` and most of what a web worker has are there; `fetch` and the other network calls are removed unless the plugin has `network`.

Paw reads plugins from a **catalog**: a folder with an `index.json` that lists them, and a folder for each. The official one is [`plugins/`](../plugins) in this repository. A folder on your computer works too, and that's how you try yours.

## Your first plugin

Make a catalog with one plugin in it:

```
my-plugins/
├── index.json
└── notes/
    ├── plugin.json
    └── main.js
```

`index.json` lists what the catalog has:

```json
{
  "version": 1,
  "plugins": [
    {
      "id": "notes",
      "name": "Notes",
      "version": "0.1.0",
      "description": "Short notes, one command away.",
      "author": "Your Name",
      "permissions": ["commands"],
      "path": "notes"
    }
  ]
}
```

`notes/plugin.json` is the plugin's manifest. It repeats the entry, without `path`, and adds which files belong to it:

```json
{
  "id": "notes",
  "name": "Notes",
  "version": "0.1.0",
  "description": "Short notes, one command away.",
  "author": "Your Name",
  "permissions": ["commands"],
  "main": "main.js",
  "files": ["main.js"]
}
```

`notes/main.js` is the plugin:

```js
paw.command("note", { description: "say hello", usage: "[name]" }, (args, tab) => {
  return `Hello, **${args || "you"}**! This tab is in \`${tab.cwd}\`.`;
});
```

Now install it:

1. In **Settings › Plugins**, type the full path of `my-plugins` in the catalog field (`~/…` works).
2. **Notes** appears under the available plugins. Click **Install** and confirm its permissions.
3. In any tab, type `/note world`.

The handler gets the text after the command and the tab it was typed in. What it returns is shown in the tab as Markdown; return nothing to show nothing. It may be `async`, and has 60 seconds to answer.

To see the official plugins again, empty the catalog field. What you installed stays installed.

> **Names.** A plugin id is 2 to 48 lowercase letters, digits and dashes. A command is 2 to 31 of the same, starting with a letter. Pick a command that isn't in `/help` yet: Paw's own commands always win, and so does the plugin that took the name first.

## Changing it and trying again

Installing copies the plugin to `~/.paw/plugins/<id>/`, and that copy is what runs. So editing your folder changes nothing until the copy is updated. Two ways to do that:

- **Through Settings.** Raise `version` in **both** `index.json` and `plugin.json`, click **Reload** beside the catalog field, then **Update** on the plugin's card. This is what your users will do. Use it whenever the manifest changed. Stored data is kept.
- **Quicker, when only code changed.** Copy the file over the installed one, then turn the plugin off and on with its switch in Settings. For a page plugin, closing its tab and opening it again is enough.

  ```sh
  cp ~/my-plugins/notes/main.js ~/.paw/plugins/notes/
  ```

If **Update** doesn't go away after updating, the version in `plugin.json` is still the old one.

**Remove** deletes the plugin with everything it stored.

## Growing it

Next, `/note` keeps notes, the status bar counts them, a tab shows them, and Paw Agent can read and add them. The whole plugin is about 75 lines. Here it is in pieces; put them in `main.js` one after another, in place of the first version.

The permissions for all of it, in `index.json` and `plugin.json`:

```json
"permissions": ["commands", "statusbar", "tabs"]
```

### Storage

```js
let notes = [];           // what we show, newest last
let undo = [];            // earlier lists, for ⌘Z
const drawings = new Set(); // one draw function for each open tab

function show() {
  paw.status(notes.length ? `✎ ${notes.length}` : "", { title: "Your notes: /note" });
  for (const draw of drawings) draw();
}

async function change(next, { undoable = true } = {}) {
  if (undoable) undo.push(notes);
  notes = next;
  show();
  await paw.storage.set("notes", notes);
}

const loaded = paw.storage.get("notes").then((saved) => {
  notes = saved || [];
  show();
});
```

`paw.storage` keeps JSON values between launches, up to 1 MB for the plugin. It needs no permission. `get` gives `null` for a key that isn't there, and setting `null` removes a key.

`paw.status` puts a short text in the status bar (`statusbar`); an empty text takes it away.

### The command

```js
paw.command("note", { description: "keep a note, or show them all", usage: "[text]" }, async (args) => {
  await loaded;
  const text = args.trim();
  if (text) {
    await change([...notes, text]);
    return `Noted. You have ${notes.length}.`;
  }
  await paw.openTab("list", { split: "right" });
});
```

`openTab` opens one of the plugin's own tabs, which is the next piece. `split: "right"` puts it in a pane beside the current tab; leave it out for a normal tab.

### A tab

A tab gives you a canvas to draw on, events for what the user does there, and Paw's own prompt line below it.

```js
const ROW = 30, PAD = 14;

paw.tab("list", { label: "Notes", placeholder: "Write a note…" }, (ctx) => {
  const g = ctx.canvas.getContext("2d");

  function draw() {
    // Sizes are in CSS pixels; the canvas has dpr times as many.
    ctx.canvas.width = Math.round(ctx.width * ctx.dpr);
    ctx.canvas.height = Math.round(ctx.height * ctx.dpr);
    g.scale(ctx.dpr, ctx.dpr);
    g.font = "13px -apple-system, system-ui, sans-serif";
    g.textBaseline = "middle";
    g.fillStyle = notes.length ? ctx.theme.fg : ctx.theme.dim;
    const lines = notes.length ? notes : ["No notes yet. Write one below."];
    lines.forEach((text, i) => g.fillText(text, PAD, PAD + ROW * (i + 0.5)));
    ctx.setStatus(notes.length === 1 ? "1 note" : `${notes.length} notes`);
  }

  ctx.on("resize", draw);
  ctx.on("input", ({ text }) => { if (text.trim()) change([...notes, text.trim()]); });
  ctx.on("key", ({ key, mod }) => {
    if (mod && key === "z" && undo.length) change(undo.pop(), { undoable: false });
  });
  ctx.on("pointer", async ({ type, x, y }) => {
    const i = Math.floor((y - PAD) / ROW);
    if (type !== "contextmenu" || !notes[i]) return;
    const picked = await paw.ui.menu([{ id: "delete", label: "Delete Note" }], { tab: ctx.tab, x, y });
    if (picked === "delete") change(notes.filter((_, n) => n !== i));
  });
  ctx.on("close", () => drawings.delete(draw));

  // For Paw Agent: see the next section.
  ctx.tool("shown", () => ({ notes }));
  ctx.tool("add", async ({ text }) => {
    if (!text?.trim()) throw new Error("The note is empty");
    await change([...notes, text.trim()]);
    return `Added. There are ${notes.length} notes now.`;
  });

  drawings.add(draw);
  draw();
});
```

Things worth knowing here:

- **The handler runs once for each tab** the user opens, and again for each one that comes back when Paw starts. The tabs of a window share one worker, so `notes` is the same for all of them, and each has its own `ctx`. A tab pulled out into a window of its own runs in another copy of the plugin there.
- **Draw again on `resize`**, even if the size didn't change. Paw sends it when the window comes back to the front, because the system may have dropped what was drawn.
- **`ctx.theme`** has the colors of the user's theme (`fg`, `bg`, `accent`, `dim`, `green`, `red`…). Use those rather than your own, and the tab fits every theme.
- **`ctx.setState(value)`** keeps something for this one tab, like a scroll position or the open file. It comes back as `ctx.state` (up to 64 KB). Notes are the same in all tabs, so they're in `paw.storage`.
- **`mod`** is ⌘ on macOS and Ctrl on Linux.
- The tab is also in the new-tab menu (**+**), as **Notes**. `menu: false` in the options keeps it out.

### Tools for Paw Agent

`ctx.tool` answers calls from Paw Agent. The manifest says which tools there are, so declare them in `plugin.json` (they don't go in `index.json`):

```json
{
  "id": "notes",
  "name": "Notes",
  "version": "0.2.0",
  "description": "Short notes, one command away.",
  "author": "Your Name",
  "min_paw": "1.6.0",
  "permissions": ["commands", "statusbar", "tabs"],
  "main": "main.js",
  "files": ["main.js", "SKILL.md"],
  "skill": "SKILL.md",
  "tools": [
    {
      "name": "shown",
      "description": "The user's notes in the Notes plugin, oldest first.",
      "input": { "type": "object", "properties": {} }
    },
    {
      "name": "add",
      "description": "Add a note to the Notes plugin. The user can undo it with Cmd+Z in the Notes tab.",
      "input": {
        "type": "object",
        "properties": { "text": { "type": "string", "description": "The note, one line." } },
        "required": ["text"]
      },
      "changes": true
    }
  ]
}
```

`SKILL.md` tells Paw Agent when to use them:

```markdown
# Notes

The Notes plugin keeps the user's short notes. Use its tools when the user
says "my notes" or "note that down".

- `notes__shown`: every note, oldest first.
- `notes__add`: adds one. Only when the user asks for it. Keep it to one line.
```

Raise the version to `0.2.0` in `index.json` too, add `"min_paw": "1.6.0"` there, and update the plugin. Then open the Notes tab with `/note` and ask Paw Agent in the tab beside it: *"What's in my notes?"*

- Paw Agent sees each tool as `<plugin id>__<tool>`: `notes__shown`.
- **A tab answers, not the plugin.** With no Notes tab open, Paw Agent is told so.
- **`changes: true`** means the tool changes something. Paw Agent then follows the tab's approval level, as for an edit (it asks first, unless you let it edit freely), and the tab says that Paw Agent changed it. Set it truthfully, and make the change undoable.
- What a tool returns goes to the user's AI provider. Return what the agent needs, not everything you have.
- The skill is about your own tools only, and at most 4 KB.
- Tools work for plugins from the official catalog and from a folder on your computer. From another catalog on the web, a plugin installs without them.

More about how this works: [plugin-tools.md](plugin-tools.md).

## More things a plugin can do

### React to what happens in tabs

With `events`:

```js
paw.on("turn", ({ tab, ok, ms, input, output, model }) => {
  if (ms > 60_000) paw.status(`last turn: ${Math.round(ms / 1000)} s`);
});
paw.on("command", ({ tab, command, code }) => {});  // a shell command ended
paw.on("prompt", ({ tab, text }) => {});            // the user sent a prompt
```

### Put text in the prompt

With `prompt`. The user reads it and presses Return:

```js
await paw.prompt(tab, "Review this change for missing tests.");
```

### Talk to a web service

With `network`, from Paw 1.7.0. Use `paw.http` rather than `fetch`: Paw makes the request, so there's no CORS, and `http://localhost` works.

```js
const API = "https://api.example.com";

paw.command("builds", { description: "the latest builds" }, async () => {
  if (!(await paw.http.hasSecret("token"))) {
    const saved = await paw.http.askSecret("token", API, { label: "API token" });
    if (!saved) return "No token, no builds.";
  }
  const r = await paw.http.request(`${API}/builds`, {
    headers: { Authorization: "Bearer {{secret:token}}" },
  });
  if (!r.ok) return `The server said ${r.status}.`;
  return r.json().map((b) => `- **${b.name}**: ${b.state}`).join("\n");
});
```

- The first request to a server asks the user; giving a secret for it counts as a yes. **Settings › Plugins** lists the servers they allowed and can take them back.
- **Never ask for a token yourself.** `askSecret` shows Paw's own field and puts the token in the Keychain, for that server only. Your plugin writes `{{secret:token}}` in a header and never sees the value.

### Draw on a plan's board

With `views`. It adds a button next to **Graph**, and your handler gets a canvas and the plan:

```js
paw.view("list", { label: "List" }, (ctx) => {
  const g = ctx.canvas.getContext("2d");
  const draw = () => {
    ctx.canvas.width = Math.round(ctx.width * ctx.dpr);
    ctx.canvas.height = Math.round(ctx.height * ctx.dpr);
    g.scale(ctx.dpr, ctx.dpr);
    g.font = "13px -apple-system, system-ui, sans-serif";
    g.fillStyle = ctx.theme.fg;
    ctx.task.steps.forEach((s, i) => g.fillText(`${s.state}: ${s.title}`, 14, 24 + i * 22));
  };
  ctx.on("resize", draw);
  ctx.on("task", draw); // the plan changed; ctx.task is the new one
  draw();
});
```

In the API a plan is called a **task**, its name before.

### Files, folders and images

`files` lists folders and opens files, `files-write` copies, moves, renames and trashes them, and `images` loads images from disk and the web. `text` reads and saves the one file Paw opened in the plugin's tab; nothing lets a plugin read the text of other files. The [reference](../plugins/README.md#writing-one) has the calls, and the [File Browser](../plugins/file-browser) uses all of them.

### See what runs on a Kubernetes cluster

`cluster` reads Agent Substrate with the user's own `kubectl` access: worker pools, workers, actors, templates and snapshots, and what changed (`paw.cluster.substrate`). It's read only: no call changes anything in the cluster. The [reference](../plugins/README.md#writing-one) has the shape, and [Substrate](../plugins/substrate) shows all of it.

### Look into and change a Kubernetes cluster

`kubernetes` reads any resource through the user's `kubectl` (`paw.kube.list`, `object`, `describe`, `logs`), and `kubernetes-write` changes them (`apply`, `replace`, `remove`, `scale`, `restart`):

```js
const { rows, columns } = await paw.kube.list({ kind: "pods", namespace: "shop" });
const r = await paw.kube.restart({ kind: "deployments.apps", namespace: "shop", name: "web" });
if (!r.done) return; // the user said no
```

- **Don't ask before a change yourself.** Paw does, in its own dialog: which cluster, which resources, and what's different in each. Your plugin can't answer it or skip it.
- **Secrets stay hidden.** Their values are `<hidden by Paw>` in all you get, and Paw refuses YAML with that in it.

The [Kubernetes](../plugins/kubernetes) plugin uses all of it.

### Which Paw it needs

`min_paw` is the oldest Paw your plugin works with. Older ones list it as needing an update instead of installing it.

| Uses | `min_paw` |
|---|---|
| `commands`, `statusbar`, `events`, `prompt`, `shell`, `tasks`, `views` | 0.8.0 |
| `tabs`, `images` | 1.2.2 |
| `files` | 1.3.0 |
| `files-write`, `paw.ui` | 1.4.0 |
| `tools` and `skill`, in a tab beside the agent's | 1.5.0 |
| tools anywhere in the window, page plugins, `text` | 1.6.0 |
| `paw.http`, icons on a tab's buttons | 1.7.0 |
| `cluster` | 1.10.0 (not in the open source 1.12 to 1.14) |
| `kubernetes`, `kubernetes-write` | 1.11.0 (not in the open source 1.12 to 1.14) |

> **Don't build on `shell` or `paw.prompt(…, { send: true })`.** Both work today, but the [plan](plugin-tools.md#passive-plugins) is to remove them: running commands and talking to an agent will be left to the user and Paw Agent.

## Page plugins: real HTML

A canvas is hard work for anything with text fields. A page plugin brings an HTML page instead. This one is a tab with a form that greets you:

`plugin.json`:

```json
{
  "id": "greeter",
  "name": "Greeter",
  "version": "0.1.0",
  "description": "A form in a tab.",
  "author": "Your Name",
  "min_paw": "1.6.0",
  "kind": "page",
  "main": "index.html",
  "permissions": [],
  "tab": { "name": "form", "label": "Greeter" },
  "files": ["index.html", "greeter.js"]
}
```

`index.html`:

```html
<!doctype html>
<html>
<head>
  <meta charset="utf-8">
  <style>
    body { margin: 16px; background: transparent; font: 13px system-ui, sans-serif; }
  </style>
</head>
<body>
  <input id="name" placeholder="Your name">
  <p id="out"></p>
  <script src="greeter.js"></script>
</body>
</html>
```

`greeter.js`:

```js
paw.tab("form", {}, async (ctx) => {
  const field = document.getElementById("name"), out = document.getElementById("out");
  document.body.style.color = ctx.theme.fg;
  const greet = () => { out.textContent = field.value ? `Hello, ${field.value}!` : ""; };
  field.value = (await paw.storage.get("name")) || "";
  greet();
  field.addEventListener("input", () => {
    greet();
    paw.storage.set("name", field.value);
  });
});
```

Its entry in `index.json` is like the first plugin's: `id`, `name`, `version`, `description`, `author`, `min_paw`, `permissions` and `path`. `kind` and `tab` stay in `plugin.json`.

Install it like the first one, then open **Greeter** from the new-tab menu (**+**).

What's different from a worker:

- **The tab is declared in the manifest** (`tab`). In the script, `paw.tab` with the same name answers it, and is called once in each tab's page.
- **No inline scripts.** Scripts go in files. Inline styles are fine.
- **Nothing from outside.** No CDN, no web fonts, no `fetch`. Bundle libraries into your files, and list every file in `files`: one that isn't listed isn't served.
- **All files sit in one folder**, with names of letters, digits, `.`, `-` and `_`. A bundler such as esbuild gets a bigger project into one file; the [Editor](../plugins/editor) is built this way.
- **No canvas and no `paw.ui`.** Use HTML for menus and questions. `alert` and `confirm` don't work in the sandbox.
- **No commands or board views.** Those are a worker's.
- **To show text files**, add the `text` permission and `"files": ["text/*"]` to `tab`. Then `/open notes.md` opens in your tab, with `ctx.readText()` and `ctx.saveText()` for that one file. See the [reference](../plugins/README.md#page-plugins).

## Debugging

| You see | It means |
|---|---|
| `✗ Notes: …` in the tab | your command's handler threw; the message is your error's |
| `/plugins` shows `error: … (line …)` | the script itself failed. The line counts from the start of what Paw runs, which has Paw's API above your code, so go by the message |
| The command isn't there | its name is taken or not allowed, or `commands` isn't in the permissions |
| “This plugin doesn't have the … permission” | add it to **both** files, raise the version and update |
| “asks for …, which isn't among the permissions you approved” | `plugin.json` asks for more than `index.json` says. Make them the same |
| Nothing is drawn | the tab's handler threw. That goes to the console only (below) |
| The plugin is gone from Settings | the installed `plugin.json` isn't valid: broken JSON, or a permission or tool Paw refuses. Installing from the catalog says what's wrong |

An error in an event handler or in a tab's handler goes to the console, which a released Paw doesn't show. While you're working on one, catch it and show it:

```js
paw.tab("list", {}, (ctx) => {
  try {
    // …
  } catch (e) {
    ctx.setStatus(String(e));
  }
});
```

A plugin that starts, fails to start or is refused a call says so in Paw's log. To see it, quit Paw and start it from a terminal:

```sh
/Applications/Paw.app/Contents/MacOS/paw
```

With a Paw you built yourself (`paw/scripts/dev-build.sh`), a right-click › **Inspect Element** opens the web inspector, with the console and your plugin's worker in it.

## Limits

| | At most |
|---|---|
| A file of the plugin, downloaded from a web catalog | 2 MB |
| `paw.storage`, the whole plugin | 1 MB |
| A tab's `ctx.setState` | 64 KB |
| A command's answer | 60 seconds |
| Status bar text | 60 characters |
| Tools | 16, each with a full name of up to 64 characters and a description of up to 1024 |
| A tool's answer | 20 seconds and 64 KB |
| The skill | 4 KB |
| `paw.http` | 60 seconds, 20 MB received, 4 MB sent |
| `images` | 50 MB for one image |
| `text` | UTF-8, 10 MB |

## Publishing

**In the official catalog.** Open a pull request that adds your plugin's folder to [`plugins/`](../plugins) and its entry to `plugins/index.json`. Before you do:

- `version`, `permissions` and `min_paw` are the same in both files, and `author` and `description` are filled in.
- Every permission is used. Fewer is better: people see the list before they install.
- Tools say truthfully whether they change something, and changes can be undone.
- The catalog's test passes:

  ```sh
  cd paw/src-tauri && cargo test official_catalog_is_valid
  ```

Every version is reviewed, so a new one goes the same way: raise `version` in both files and open a pull request.

**In a catalog of your own.** Put the folder from [Your first plugin](#your-first-plugin) on any web server, or in a public GitHub repository. People type its address in **Settings › Plugins**: the URL of the folder that holds `index.json`. For GitHub that's the raw one:

```
https://raw.githubusercontent.com/<you>/<repository>/main/
```

Paw reads one catalog at a time, and plugins from one like this don't get tools for Paw Agent.

## Examples to read

| Plugin | Shows how to |
|---|---|
| [Snippets](../plugins/snippets) | write a command with subcommands and storage |
| [Pomodoro](../plugins/pomodoro) | run a timer in the status bar |
| [Usage Meter](../plugins/usage-meter) | follow events |
| [Plan Graph 3D](../plugins/task-graph-3d) | draw a board view with WebGL |
| [Grafana](../plugins/grafana) | use `paw.http` with a token, and give Paw Agent tools |
| [File Browser](../plugins/file-browser) | list and change files, open images, follow a tab's folder |
| [Editor](../plugins/editor) | build a page plugin with a bundler |
| [Substrate](../plugins/substrate) | build a page plugin without a bundler, and read a cluster |
| [Kubernetes](../plugins/kubernetes) | list, edit and delete things with Paw asking first, and let Paw Agent propose a change |
