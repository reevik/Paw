# Plugins that agents can use

**Status: design, not built.** This is the plan for the next version of Paw's
plugin API. Nothing here exists yet except where it says "today".

## In short

- A plugin **shows and holds content**. It never starts anything itself.
- An agent **reads and changes** that content through **functions the plugin
  declares**, and a **skill** that comes with the plugin tells it when and how.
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
| **Agent** | calls the plugin's declared functions; reads and changes its content | reaches the plugin directly; calls functions of plugins outside its tab |
| **Paw** | delivers data to plugins; passes calls both ways; carries out actions; keeps undo | trusts a plugin's output as instructions |
| **You** | install plugins; act in their tabs; see and undo every change | |

## Two kinds of plugin

| | Worker plugin (today) | Page plugin (new) |
|---|---|---|
| Runs in | a web worker | a sandboxed iframe in the plugin's tab |
| Shows | pixels on an `OffscreenCanvas` | real HTML: text, fields, an editor |
| Talks to Paw | messages (`postMessage`) | the same messages |
| Own thread | yes | no: shares the window's main thread |
| Good for | commands, status bar, events, visualizations, the File Browser | editors, forms, rendered documents, anything using web libraries |

Workers stay the default. A plugin asks for a page with `"kind": "page"` in its
manifest; the install dialog says that it brings its own page.

### The page sandbox

- `sandbox="allow-scripts"` and nothing else: an opaque origin, no same-origin
  access, no forms, popups, downloads or navigating away.
- The page is served by Paw from the plugin's own files, with a strict CSP:
  no network (`connect-src 'none'`), images only from `blob:` and `data:`,
  scripts and styles only from the plugin itself.
- **It must not reach Tauri's bridge.** Tauri checks where a bridge call comes
  from, and an opaque origin shouldn't pass. This isn't taken on trust: a test
  in Paw's suite opens a page plugin and checks that calls to the backend from
  inside it fail. Page plugins don't ship until it passes.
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
| `shell` | runs commands in the tab's shell | needs your confirmation every time |
| `network` | `fetch` and friends | unchanged, but a review focus: it's the one way out |

The File Browser keeps working: every copy, move, rename, trash and `cd` follows
your click or key in its tab.

## Agent tools

### In the manifest

```json
{
  "id": "file-browser",
  "version": "2.0.0",
  "min_paw": "1.6.0",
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

- `input` is a JSON Schema, as in MCP.
- `changes: false` marks a function that only reads. Paw tells agents
  (MCP's `readOnlyHint`); Paw Agent runs such tools without asking, as it
  already does for MCP tools marked read-only (`McpSetup.read_only`).
- Functions are few and coarse: get the content, get the selection, replace or
  edit the content. Not one per button.

### Names

Every plugin's tools go through the one `paw` server, so each name carries the
plugin's id: the File Browser's `shown` reaches agents as
**`file-browser__shown`** (Claude Code shows it as `mcp__paw__file-browser__shown`).

- **No clashes between plugins.** A plugin id is unique: Paw installs a plugin
  into a folder named after its id (`valid_id` in `plugins.rs`: lowercase
  letters, digits and `-`), so two plugins with the same id can't both be
  installed. Two plugins may both have a `shown`; their full names differ.
- **Names within a plugin** are unique, lowercase letters, digits and `_`
  (`^[a-z][a-z0-9_]*$`); Paw refuses a manifest with two tools of one name.
- **Length.** Many models allow at most 64 characters in a tool name, and
  agents add their own prefix (`mcp__paw__`, 10 characters). So `<id>__<name>`
  may be at most 54 characters; Paw refuses a manifest whose tools don't fit.
- **Descriptions name the plugin** ("What the File Browser shows: …"), so the
  agent can tell tools of different plugins apart by what they say too.
- **Two tabs of one plugin** in an agent's tab group (two File Browsers, say)
  share the tool names. A call goes to the one you used last; its result says
  which tab answered.

### In the plugin

```js
paw.tool("shown", async () => ({ folder, items, selected }));
paw.tool("select", async ({ names }) => { selectByName(names); return { selected: names }; });
```

The same call exists in a page plugin. A tool's result is JSON, at most 64 KB;
Paw cuts it off beyond that and says so.

### How agents reach them

Paw runs agents of several kinds. All of them take tools over MCP, so Paw
offers the open plugins' tools as **one MCP server, `paw`**:

```text
agent ──MCP (stdio)──> paw --mcp ──daemon socket──> daemon ──> window ──> plugin
```

- `paw --mcp` is a small mode of Paw's own binary (like `--daemon`). It speaks
  MCP on stdin and stdout and forwards calls over the daemon's socket
  (`~/.paw/daemon.sock`, which only you can open).
- The daemon passes the call to the window, where plugins run. With the window
  closed, the tools answer that Paw's window isn't open.
- **Registered per launch, not in your config files.** The `paw` server must
  not appear in Claude Code or Codex when you use them outside Paw, where its
  tools don't exist. So Paw passes it when it starts an agent.
- **Every agent gets it.** How, per agent (see [Every agent](#every-agent)).
- **Paw Agent** gets the tools directly, without MCP.

### Which tools an agent sees

Only those of plugin tabs **in its own tab group**: a plugin pane beside its
tab, or a plugin tab that follows it (`plugin.follows`, as the File Browser
does today). Paw starts the agent with `PAW_TAB=<its tab id>`; `paw --mcp`
reads it and asks the daemon for that tab's tools. The tool list changes as
plugin panes open and close (MCP's `tools/list_changed`).

## Skills

A plugin's `SKILL.md` tells the agent when to use it, typical workflows, and
pitfalls, in the usual skill format (front matter with `name` and
`description`).

- **Paw delivers it, it isn't installed.** Paw's skill catalog installs skills
  into `~/.claude/skills` and `~/.agents/skills`, but a plugin's skill there
  would also show up outside Paw. Instead it goes out as the `paw` MCP server's
  instructions, and to Paw Agent with its tools, only while the plugin's tools
  are offered.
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
  agent's approval level: Paw Agent asks as for an edit; other agents use their
  own prompts.
- **Your content goes to the model provider.** Whatever an agent reads from a
  plugin goes to the AI provider, like anything else it reads. The install
  dialog says so for plugins with tools.

### And `setContext`

With tools, an agent asks for what a plugin shows when it needs it. The
automatic context (`ctx.setContext`, `takeViewContext`) stays only for agents
without plugin tools, and goes when every agent Paw runs has them.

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

**Other catalogs** (Settings › Plugins › source) aren't reviewed. Their plugins
install as today, but **without agent tools and skills**, and the install
dialog says the plugin isn't from the official catalog.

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
| A fake "enter your API key" box | it can't leave the tab: no network, no way out; Paw frames page plugins |
| A page plugin freezes the window | can't be prevented, only kept rare: review, and heavy work in the plugin's own worker |
| A library in a plugin gets compromised | review of every version; the sandbox limits what it can do |
| A plugin from an unreviewed catalog | installs without tools or skills, with a warning |

## Decisions

1. **Every agent gets plugin tools.** Paw passes the `paw` server to each agent
   it starts, in the way that agent offers:

   <a id="every-agent"></a>

   | Agent | How Paw passes the `paw` server at start | Checked |
   |---|---|---|
   | Paw Agent | built in: its own tool list | — |
   | Claude Code | `--mcp-config <file>` | on this Mac (`claude --help`) |
   | opencode | `OPENCODE_CONFIG_CONTENT` (config as JSON in an environment variable) | on this Mac (in its binary); merging with your own config to be tried |
   | Codex | `-c mcp_servers.paw.command=…` (Codex's config overrides) | not installed here: to verify |
   | Gemini CLI, Qwen Code | no start option known; a settings file Paw points it to by environment variable, if it has one | not installed here: to verify |
   | Cursor Agent | not known yet | not installed here: to verify |
   | Goose | `--with-extension <command>` | not installed here: to verify |
   | Aider | no MCP support | a real gap: no plugin tools unless Aider gains MCP |
   | Copilot CLI (not a built-in agent; only if you add it) | `--additional-mcp-config <json>`; the skill needs `--allow-all-mcp-server-instructions`, since it leaves servers' instructions out otherwise | on this Mac (`copilot --help`) |

   An agent with no way to take a server at start is a gap to close before the
   feature counts as done, not a reason to leave that agent out. Where an agent
   can't take server instructions, Paw puts the skill at the start of the
   agent's first message instead.
2. **Tools work while Paw's window is open.** Plugins run in the window, not in
   the background like factory runs. With the window closed, a tool call
   answers that Paw's window isn't open.
3. **Gesture rules** (proposed, to confirm): what counts as you acting in a
   plugin's tab is a click, a key press (not ⇧, ⌃, ⌥ or ⌘ alone), a drop, or a
   command you typed for it, but not moving the mouse or scrolling. A proposal
   is carried out if it arrives within 5 seconds of that, in the same tab
   (browsers use about the same). Anything later, or from another tab, asks you
   first.
4. **`shell` and `prompt` need nothing migrated.** No official plugin uses
   `shell`. Snippets uses `prompt`, but only to put a saved text in your prompt
   (never `send`) after you typed `/snip`, which counts as you acting, so it
   keeps working.
5. **A plugin never talks to an agent.** The agent asks the plugin (its tools);
   the plugin proposes actions to Paw (gesture rules). `paw.prompt`'s `send`
   option goes: a plugin can put text in your prompt, and you decide whether to
   send it.

## Building it

1. **Agent tools for worker plugins**: `paw.tool`, the `tools` and `skill`
   manifest fields, the `paw --mcp` server, per-launch registration for Claude
   Code, Paw Agent's tools, `PAW_TAB` scoping, results marked as plugin data,
   undo. The File Browser becomes the first plugin with tools (`shown`,
   `select`).
2. **Passive plugins**: actions as proposals; gesture and confirmation rules;
   the File Browser moves to them.
3. **Page plugins**: the sandboxed iframe, Paw serving its files with the CSP,
   the bridge test, the install dialog.
4. **More agents**: per-launch MCP for each agent that supports it.

Each step is a Paw release with its own `min_paw`, so an older Paw marks plugins
that need a newer one as unsupported, as it does today.
