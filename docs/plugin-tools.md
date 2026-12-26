# Plugins that agents can use

**Status: partly built.** Agent tools (Paw 1.5.0), tools from the whole window
and page plugins (Paw 1.6.0) are in Paw. [Passive plugins](#passive-plugins)
are still a plan. To write a plugin, start with [Writing plugins](plugins.md).

## In short

- A plugin **shows and holds content**. It never starts anything itself.
- **Paw Agent** reads and changes that content through **functions the plugin
  declares**, and a **skill** that comes with the plugin tells it when and how.
  (Every tab runs Paw Agent, Paw's own agent built on Rig: the CLI agents are
  switched off, `CLI_AGENTS = false` in `app.js`.)
- **Paw sits in between.** It passes every call, checks it, scopes it to the
  right tab, and shows you every change.
- Plugins in the official catalog are **reviewed**, every version.
- A plugin can be a **worker** (draws on a canvas, as today) or a **page** (a
  sandboxed iframe with real HTML), so editors and forms become possible.

## Why

Today a plugin runs in a web worker, draws on a canvas, and asks Paw for things
by message: list a folder, copy files, run a command in the tab's shell, put
text in the prompt. Paw checks each request against the permissions you granted
at install. This is safe, but:

- **Agents can't use plugins.** The only way an agent learns what a plugin
  shows is `ctx.setContext`: Paw adds the text of every plugin view on screen to
  your next message whenever it changed (`takeViewContext` in `app.js`). The
  agent can't ask for it when it needs it, and can't change anything in a
  plugin.
- **Plugins act on their own.** With `shell`, `prompt` or `files-write`, a
  plugin can do things in the background, while you're working elsewhere.
- **Plugins can only draw.** A worker has no HTML, so a plugin can't offer a
  text editor, a form or a rendered document, and can't use React, CodeMirror,
  mermaid or KaTeX.

## Roles

| | Does | Never does |
|---|---|---|
| **Plugin** | shows content; holds its state; answers calls from Paw; proposes actions | acts on its own; talks to agents; reaches Paw's window or backend |
| **Agent** | calls the plugin's declared functions; reads and changes its content; opens and closes plugin tabs in its window | reaches the plugin directly; calls functions of plugins outside its window; acts in other agents' tabs |
| **Paw** | delivers data to plugins; passes calls both ways; carries out actions; keeps undo | trusts a plugin's output as instructions |
| **You** | install plugins; act in their tabs; see and undo every change | |

## Two kinds of plugin

| | Worker plugin | Page plugin (Paw 1.6.0) |
|---|---|---|
| Runs in | a web worker | a sandboxed iframe in the plugin's tab |
| Shows | pixels on an `OffscreenCanvas` | real HTML: text, fields, an editor |
| Talks to Paw | messages (`postMessage`) | the same messages |
| Own thread | yes | no: shares the window's main thread |
| Good for | commands, status bar, events, visualizations, the File Browser | editors, forms, rendered documents, anything using web libraries |

Workers stay the default. A plugin asks for a page with `"kind": "page"` in its
manifest; the install dialog says that it brings its own page. The Editor
(`plugins/editor`, CodeMirror 6) is the first one.

### The page sandbox

- `sandbox="allow-scripts"` and nothing else: an opaque origin, no same-origin
  access, no forms, popups, downloads or navigating away.
- The page is served by Paw from the plugin's own files at
  `pawplugin://<id>/` (a custom scheme; the window's CSP allows only it in
  frames), with a strict CSP of its own: no network (`connect-src 'none'`),
  scripts only from the plugin's files (no inline scripts), styles, images,
  fonts and media from its files, `data:` and `blob:`, no frames, workers,
  objects or forms. Paw serves only files its manifest lists, and only for
  enabled page plugins (`plugins.rs › page_response`).
- **It must not reach Tauri's bridge.** Every bridge call carries a key that
  Tauri injects into the main frame only (on macOS and Linux; on Windows it
  goes into every frame, so page plugins must stay off there if Paw ever runs
  on Windows). WebKit's message handler is still reachable from a frame, but a
  call without the key is refused (`__TAURI_INVOKE_KEY__ expected … but
  received …` in Paw's stderr) before any command runs.
- Paw's first script in the page (`__paw.js`, the same API as a worker's)
  checks this every time: if the page sees any of Tauri's objects, can read
  Paw's window, or doesn't have the opaque origin, Paw turns page plugins off
  for the session and says why in the log.
- Checked by hand on Paw 1.6.0 (macOS) with a probe page: origin `"null"`, no
  Tauri objects, Paw's window unreadable, inline scripts, `fetch` (localhost,
  `ipc://`, another plugin's `pawplugin://`), remote images and navigating
  the top window all blocked, and a well-formed bridge call with a made-up
  key refused, with nothing written.
- Paw identifies a page's messages by the frame they come from
  (`event.source`), never by their origin, since every sandboxed frame has the
  origin `"null"`. Every message is checked like a worker's.
- It stays inside its tab and can't draw over the rest of Paw's window. Paw
  draws the tab's header and a visible edge, so it's clear what is the plugin.

## Passive plugins

A plugin gets data from Paw and returns content. Anything that changes
something outside the plugin is a **proposal**: Paw carries it out only

- **right after you clicked or typed in that plugin's tab** (the same rule
  browsers use for popups and the clipboard), or
- **after you confirm**, for anything risky or not tied to a gesture.

So nothing happens in the background, or while you're working elsewhere.

What becomes of today's permissions:

| Permission | Today | In this design |
|---|---|---|
| `commands` | adds slash commands; prints in tabs | unchanged: you typed the command |
| `statusbar` | shows text in the status bar | unchanged: content out |
| `events` | hears prompts, turns, shell commands | unchanged: data in |
| `tasks` | reads plans | unchanged: data in |
| `views` | draws on a plan's board | unchanged |
| `tabs` | opens tabs and draws in them | opening a tab is a proposal (on a gesture, or from a command) |
| `images` | opens images from disk and the web | unchanged: Paw reads them and hands over only images |
| `files` | lists folders, opens files | listing unchanged; opening a file is a proposal |
| `files-write` | copies, moves, renames, trashes | proposals, carried out on your gesture in its tab |
| `prompt` | puts text in the prompt, or sends it to the agent (`{ send: true }`) | putting text in: a proposal; **sending is removed**: a plugin never talks to an agent, you press Enter |
| `shell` | runs commands in the tab's shell (`paw.run`) | **removed**: a plugin never runs commands, not even with your confirmation |
| `network` | `fetch` and friends; `paw.http` (Paw 1.7.0): requests made by Paw, only to origins the user allowed, with secrets (tokens) kept in the Keychain that the plugin never sees | a review focus: it's the one way out |
| `cluster`, `kubernetes` | reads a Kubernetes cluster through your `kubectl` (Paw 1.10.0 and 1.11.0); Secrets stay hidden | unchanged: data in |
| `kubernetes-write` | changes resources there (Paw 1.11.0) | already a proposal: Paw shows what would change and asks |

The File Browser keeps working: every copy, move, rename, trash and `cd` follows
your click or key in its tab.

## Agent tools

### In the manifest

```json
{
  "id": "file-browser",
  "version": "2.0.0",
  "min_paw": "1.5.0",
  "permissions": ["tabs", "images", "files", "files-write"],
  "skill": "SKILL.md",
  "tools": [
    {
      "name": "shown",
      "description": "What the File Browser shows: its folder, the items in it, and which are selected.",
      "input": { "type": "object", "properties": {} },
      "changes": false
    },
    {
      "name": "select",
      "description": "Select items in the File Browser by name, so the user sees which ones you mean.",
      "input": { "type": "object", "properties": { "names": { "type": "array", "items": { "type": "string" } } }, "required": ["names"] },
      "changes": true
    }
  ]
}
```

- `input` is a JSON Schema, as for any tool a model calls.
- `changes: false` marks a function that only reads. Paw Agent runs such tools
  without asking, as it already does for MCP tools marked read-only
  (`McpSetup.read_only`).
- Functions are few and coarse: get the content, get the selection, replace or
  edit the content. Not one per button.

### Names

All plugins' tools sit in Paw Agent's one tool list, so each name carries the
plugin's id: the File Browser's `shown` reaches Paw Agent as
**`file-browser__shown`**.

- **No clashes between plugins.** A plugin id is unique: Paw installs a plugin
  into a folder named after its id (`valid_id` in `plugins.rs`: lowercase
  letters, digits and `-`), so two plugins with the same id can't both be
  installed. Two plugins may both have a `shown`; their full names differ.
- **Names within a plugin** are unique, lowercase letters, digits and `_`
  (`^[a-z][a-z0-9_]*$`); Paw refuses a manifest with two tools of one name.
- **Length.** Many models allow at most 64 characters in a tool name. So
  `<id>__<name>` may be at most 64 characters; Paw refuses a manifest whose
  tools don't fit.
- **No clash with Paw Agent's own tools** (`read`, `search`, `list`, `write`,
  `edit`, `delete`, `move`, `shell`, and MCP tools as `mcp__server__tool`): a
  plugin's tool always has `__` after its id, and Paw refuses the plugin id
  `mcp`.
- **Descriptions name the plugin** ("What the File Browser shows: …"), so the
  agent can tell tools of different plugins apart by what they say too.
- **Two tabs of one plugin** in the window (two File Browsers, say) share
  the tool names. Paw adds a `tab` argument to every plugin tool: Paw Agent
  names the tab it means (an id from `paw__window`). Without it, the call goes
  to a tab that answers that tool (each tab tells Paw which tools it answers,
  as it calls `ctx.tool`), one on screen or following the agent's tab first,
  then the one you used last (clicked or typed in).

### In the plugin

Each tab answers for itself (`ctx.tool`, in the handler of `paw.tab`), since
what a tool reads or changes is what that tab shows:

```js
paw.tab("files", { folders: true }, (ctx) => {
  ctx.tool("shown", () => ({ folder, items, selected }));
  ctx.tool("select", ({ names }) => { selectByName(names); return { selected: names }; });
});
```

A handler returns text, or an object Paw sends as JSON; one that throws gives
Paw Agent the error. A result is at most 64 KB; Paw cuts it off beyond that.
The same call will exist in a page plugin.

### How Paw Agent reaches them

Paw Agent runs in Paw's daemon; plugins run in the window. A call goes:

```text
Paw Agent (daemon) ──daemon socket──> window ──> plugin ──> back the same way
```

- Before each prompt the window tells the daemon which plugin tools the tab
  has now (`paw_agent_plugins`); Paw Agent builds its tool list every turn, so
  it follows.
- Paw Agent calls a plugin tool like any other tool. The daemon sends the call
  to the window over the socket they already share (`~/.paw/daemon.sock`, which
  only you can open), the window hands it to the plugin, and the result comes
  back as the tool's result.
- With the window closed, nobody answers: after 30 seconds the call fails,
  saying Paw's window may be closed.
- No MCP server is needed while Paw Agent is the only agent. If CLI agents come
  back, the same tools can be offered to them as one MCP server; that is a
  separate step, not part of this design.

### Which tools Paw Agent sees

Paw Agent in any tab gets the tools of **every running plugin** with tools,
answered by that plugin's tabs in **Paw's window** (Paw has one window), and
Paw's own **window tools**. Until Paw 1.6.0 it got only those of the plugin
tabs in its own tab group (one following it, or one on screen while it was);
that wasn't enough for "close the editor" or "open the second image beside
you" in a window with several panes.

All plugins' tools are offered every turn, not only those with a tab open:
Paw Agent fixes its tool list when a prompt starts, so a tab it opens during
the turn (an Editor, say) can answer at once. A call for a plugin with no tab
open answers that there's none, and that `paw__open` opens one.

### Paw's window tools

The window's own tools, under the reserved id `paw` (Paw refuses a plugin
called `paw`, as it refuses `mcp`), answered by Paw itself, not a plugin:

| Tool | Does | `changes` |
|---|---|---|
| `paw__window` | the panes (in reading order, where each is: "left", "top right"…), every tab (agent tabs: agent, folder, working or not; plugin tabs: plugin, what it shows: file, folder, image, status; unsaved; the tools it answers), which is the agent's own, which has the keys | no |
| `paw__open` | beside the agent's tab: a file (an image in the Image tab, a text file in the Editor), a tab not on screen, or the agent's File Browser | yes |
| `paw__close` | a plugin tab, by id | yes |

- **Only plugin tabs.** Paw Agent sees agent tabs (to know what else is going
  on) but can't act in them, close them or read their conversations.
- **Only Paw's own tabs.** `paw__open` shows files in plugin tabs, never in
  another app: a file no plugin tab shows is refused, and so are web
  addresses and folders (a File Browser shows the folder of the tab it
  follows; its own `go` tool moves it).
- **Nothing lost.** `paw__close` refuses a tab with unsaved changes: the user
  saves or closes it.
- **The keys stay where they are.** What Paw Agent opens goes beside its own
  tab, and the focus stays with the pane you were in.
- These are the agent acting, not a plugin, so the gesture rules don't apply:
  `changes` tools follow the tab's approval level, as for an edit.
- What they return (titles, file names, a status a plugin set) is marked as
  content, like a plugin's results.

## Skills

A plugin's skill (a Markdown file, named by the manifest's `skill`) tells the
agent when to use its tools, typical workflows, and pitfalls.

- **Paw delivers it, it isn't installed.** Paw's skill catalog installs skills
  into `~/.claude/skills` and `~/.agents/skills`, but a plugin's skill there
  would also show up outside Paw. Instead Paw adds it to Paw Agent's
  instructions for that tab, only while the plugin's tools are offered.
- **Short, and about its own tools only.** At most 4 KB. It never tells the
  agent to run commands, read files or use other tools: review turns that down.
- **Shown at install**, next to the permissions, so you see what the agent will
  be told.

## Results and changes

- **A tool's result is data, never instructions.** Paw wraps it as coming from
  the plugin (`<plugin name="file-browser">…</plugin>`) so the agent treats it
  as content. A perfectly honest plugin can still pass on text someone else
  wrote (a file, a web page, a note), and that's where prompt injection comes
  from.
- **Changes are visible.** When an agent's call changes a plugin's content, its
  tab shows that the agent did it, as a line under the header.
- **Changes are undoable.** Each changing call is one step in the plugin's
  undo; a plugin with `changes: true` tools must support undo, and review checks
  it.
- **Approval.** Read-only tools run without asking. Changing tools follow the
  tab's approval level (ask, edits, auto…): Paw Agent asks as for an edit.
- **Your content goes to the model provider.** Whatever an agent reads from a
  plugin goes to the AI provider, like anything else it reads. The install
  dialog says so for plugins with tools.

### And `setContext`

With tools, Paw Agent asks for what a plugin shows when it needs it, so the
automatic context went with them: `ctx.setContext` does nothing since Paw
1.5.0 (it stays, so older plugins don't break).

## Review and the catalog

Plugins in the official catalog (`plugins/` in this repository) are reviewed,
**every version**: a new version reaches users only when `index.json` lists it,
and that change is reviewed like the code.

The review covers:

- **The code**, including every library bundled with it, at the versions
  bundled.
- **The skill:** only about the plugin's own tools; no instructions to run
  commands, read files, use other tools or ignore other instructions.
- **The tools:** descriptions that say what they do; `changes` set truthfully;
  undo for changing ones; results that don't pass on more than needed.
- **The permissions:** each one used and needed. `network` together with tools
  or file access gets a close look, since it's the only way data can leave.
- **A page plugin's CSP** and files: nothing loaded from elsewhere.

**Other catalogs** on the web (Settings › Plugins › source) aren't reviewed.
Their plugins install as today, but **without agent tools and skills**, and
the install dialog says so. A catalog in a **folder on your Mac** is the
exception: that's where a plugin is written and tried, so its tools work.
Paw notes in each installed plugin's `plugin.json` where it came from.

## Threats and answers

| Threat | Answer |
|---|---|
| A plugin reads your conversations or Paw's state | it runs in a worker or a sandboxed page; it only gets what Paw sends it |
| A plugin calls Paw's backend | no bridge in a worker; a page's opaque origin is refused, and a test proves it |
| A plugin acts behind your back | actions are proposals, carried out on your gesture or confirmation |
| A plugin sends data away | no network without `network`, which review looks at closely; a page's CSP blocks the rest |
| A skill tells the agent to do harm | skills are reviewed and limited to the plugin's tools; shown at install |
| Prompt injection through a tool result | results are marked as plugin data; the agent's approvals still apply |
| An agent garbles a plugin's content | changes are shown and undoable |
| A plugin asks for a token | `paw.http.askSecret`: Paw's own field, not the plugin's; the token goes to the Keychain, bound to one origin, and the plugin only writes `{{secret:name}}` |
| A fake "enter your API key" box | it can't leave the tab: no network, no way out; Paw frames page plugins |
| A page plugin freezes the window | can't be prevented, only kept rare: review, and heavy work in the plugin's own worker |
| A library in a plugin gets compromised | review of every version; the sandbox limits what it can do |
| A plugin from an unreviewed catalog | installs without tools or skills, with a warning |

## Decisions

1. **Paw Agent is the only agent.** The CLI agents are switched off, so plugin
   tools go to Paw Agent directly, without MCP. Offering them to CLI agents
   (as one MCP server) is a separate step if those ever come back.
2. **Tools work while Paw's window is open.** Plugins run in the window, not in
   the background like factory runs. With the window closed, a tool call
   answers that Paw's window isn't open.
3. **Gesture rules**: what counts as you acting in a
   plugin's tab is a click, a key press (not ⇧, ⌃, ⌥ or ⌘ alone), a drop, or a
   command you typed for it, but not moving the mouse or scrolling. A proposal
   is carried out if it arrives within 5 seconds of that, in the same tab
   (browsers use about the same). Anything later, or from another tab, asks you
   first.
4. **No shell for plugins.** The `shell` permission and `paw.run` go: a plugin
   can't run commands, with or without your confirmation. Commands are run by
   you or by Paw Agent, under its approval level and sandbox. No official
   plugin uses `shell`, so nothing breaks; a plugin that asks for it is refused
   at install.
5. **A plugin never talks to an agent.** The agent asks the plugin (its tools);
   the plugin proposes actions to Paw (gesture rules). `paw.prompt`'s `send`
   option goes: a plugin can put text in your prompt, and you decide whether to
   send it. Snippets keeps working: it only puts a saved text in your prompt
   (never `send`), after you typed `/snip`, which counts as you acting.

## Building it

1. **Agent tools for worker plugins** (done, Paw 1.5.0): `ctx.tool`, the `tools` and `skill`
   manifest fields, the tools in Paw Agent's tool list (daemon ↔ window),
   scoping to the tab group (the whole window since 1.6.0), the skill in Paw Agent's instructions, results
   marked as plugin data, undo. The File Browser becomes the first plugin with
   tools (`shown`, `select`).
2. **Passive plugins**: actions as proposals; gesture and confirmation rules;
   the File Browser moves to them.
2a. **The whole window** (done, Paw 1.6.0): plugin tools from every tab in the
   window, the `tab` argument, Paw's window tools (`paw__window`,
   `paw__open`, `paw__close`); the File Browser's `go`.
3. **Page plugins** (done, Paw 1.6.0): the sandboxed iframe, Paw serving its
   files with the CSP, the bridge check, the install dialog, the `text`
   permission. The Editor is the first page plugin.
Each step is a Paw release with its own `min_paw`, so an older Paw marks plugins
that need a newer one as unsupported, as it does today.
