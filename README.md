<p align="center">
  <img src="paw/ui/icon.png" width="128" height="128" alt="Paw">
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache%202.0-blue.svg" alt="License: Apache 2.0"></a>
  <a href="https://github.com/reevik/Paw/releases/latest"><img src="https://img.shields.io/badge/Get%20the%20latest%20Paw-black?logo=apple&logoColor=white" alt="Get it for Apple Silicon"></a>
</p>

<h1 align="center">Agentic Terminal Multiplexer</h1>
<p align="center">
     An (Maybe?) Terminal which runs VIM and the agents prompts from the same input.
</p>


<p align="center">
  <img src="docs/anim/factory.webp" alt="A factory in Paw: Run a task, its nodes run one after another and side by side, the draft waits for approval, and after Approve the reply is sent">
</p>


## What is Paw? 

Paw is a terminal multiplexer built for working with agents. Jump between an agent and your shell without missing a beat.

Paw runs on macOS . [The latest release](https://github.com/reevik/Paw/releases/latest) has a DMG for macOS. 


## Main features

- **Tabs and split panes.** Every tab is a session with its own agent, model and shell. Split side by side (⌘D) or stacked (⌘⇧D), switch tabs within a pane, and keep related tabs in groups.

  <img src="docs/anim/multiplexer.webp" width="720" alt="Paw Agent works in one pane while git status runs in a split beside it and a second agent on another model sums up the open pull requests below; a new tab opens in that pane, then the earlier one comes back">

- **Paw Agent.** A built-in agent on your own models: Anthropic, GitHub Copilot, ChatGPT, OpenRouter, Ollama or any OpenAI-compatible provider.
- **Plans.** Describe a goal with `/plan`; a planner splits it into steps for your agents, you review the plan, and it runs them in order or side by side, shown as a graph (or in 3D). Steps that need you wait for your approval.

  <img src="docs/anim/plans.webp" width="720" alt="/plan Add sign-in with GitHub: the planner proposes five steps as a graph, Run runs the two research steps side by side, then the rest, until the plan is done">

- **Factories.** Pipelines of agents you describe once in a YAML file, started by a schedule, a watched command, a webhook, an event or a file change. See [Factories](#factories) below.

  <img src="docs/anim/factory.webp" width="720" alt="A factory in Paw: Run a task, its nodes run one after another and side by side, the draft waits for approval, and after Approve the reply is sent">

- **A shell in every tab.** Run commands next to the agent in your own shell, then pass their output to the agent with one click.

  <img src="docs/anim/agent.webp" width="720" alt="A tab with Paw Agent and the shell: git log runs in the shell, its output goes along to the agent, which runs the tests and explains why one fails">

- **Files and images.** `/open` shows the tab's folder in a pane beside it, as Finder shows it, and follows the tab as you `cd`: thumbnails of your images, copy and paste, drag to move, rename, Get Info and the Trash. An image (from disk or a URL) opens in an Image tab with zoom and pan, and a text file opens in the Editor. Paw Agent in any pane knows what's open in the window: it can see what they show, select files, move the File Browser to another folder, and open or close those tabs when you ask. The File Browser and the Editor are plugins from the [catalog](plugins).

  <img src="docs/files.webp" width="720" alt="A tab's shell listing an images folder, the File Browser beside it with folders and image thumbnails, and the selected image open in an Image tab, fitted to the pane">

- **Keeps running.** Agents run in a background process with a menu bar icon, so closing or quitting the window doesn't stop their work. Open Paw again and each tab re-attaches to its agent and shell, with what happened meanwhile.

  <img src="docs/anim/reattach.webp" width="720" alt="Paw Agent starts on a question, the window is quit with Command-Q, the menu bar icon shows the tab still working, and Open Paw brings the tab back re-attached with the finished answer">

- **Sessions.** Each session's conversation, scripts and files are kept in `~/.paw`. `/sessions` (or the count in the status bar) lists them; a completed one reopens in a new tab and its conversation carries on. `/stats` shows your usage per day, week and month.

  <img src="docs/anim/sessions.webp" width="720" alt="The status bar's session count opens /sessions: active and completed sessions with when, size, agent and folder; a click reopens a completed one in a new tab, where the conversation goes on">

- **Memory.** Paw Agent remembers what a later session should know: how a project is built and deployed, its infrastructure, commands that worked, your preferences. It saves memories as it works, and every new session starts with them, per project and globally. `/learn` goes through your past sessions for what's worth keeping, and Settings › General can have it do that on its own every hour, day or week; `/memory` shows what's remembered. Memories are plain Markdown files in `~/.paw/memory`, and never hold secrets.

- **Fork a conversation.** **Fork Tab** (the tab's menu, File, or `/fork`) opens a new tab that goes on from a tab's conversation, so you can try another way without losing the first.

  <img src="docs/anim/fork.webp" width="720" alt="Fork Tab from a tab's menu: a new tab carries on the conversation and tries another way, while the first stays as it was">

- **Plugins.** Extend Paw with commands, status bar items and plan board views, from the [official catalog](plugins) or your own: [Writing plugins](docs/plugins.md) shows how. The catalog has a file browser, an editor, Grafana dashboards, your [Kubernetes](plugins/kubernetes) clusters and more.
- **MCP servers.** The MCP panel lists and changes every agent's servers, local and remote. Remote servers that ask you to sign in (OAuth) get a **Sign in** button for Paw Agent: you sign in in the browser, and the token stays in the Keychain and is renewed when it runs out.
- **Sandbox.** Paw Agent can work in a sandbox (macOS's own; bubblewrap on Linux): changes only in its project folder, only the programs you allow, and the network only if you let it. See [Sandbox](docs/sandbox.md).

  <img src="docs/anim/sandbox.webp" width="720" alt="The sandbox turned on from the status bar: Paw Agent tries curl, the sandbox blocks it, and Allow in this tab lets it run">

- **Your look and language.** Themes for light and dark, your choice of font and size, and Paw in English, German or Turkish; Paw Agent answers in the language you pick.
- **Your keys.** Change Paw's shortcuts in **Settings › Keys**: click one and press the new keys. A key that's already taken (by another shortcut or by macOS) is turned down, with what uses it.

## Factories

<p align="center">
  <img src="docs/factories.webp" alt="A factory in Paw: its nodes as a graph with a loop back to the start, a wait node's checks beside it, and the run's timeline below">
</p>

A factory is a pipeline of agents that Paw runs in the background, so it keeps going while the window is closed. You describe it once in `~/.paw/factories/<name>.yaml`, or ask Paw Agent to write it:

```yaml
name: Create Release
folder: ~/Developer/my-app
trigger:
  watch: ./new-commit.sh     # a run for each new commit
  every: 30s
  fires: each
nodes:
  - id: bump
    title: Bump the version and update the changelog
    prompt: Bump the minor version, add a changelog entry for the new commit, and commit it.
  - id: publish
    title: Push to origin
    needs: [bump]
    tools: [shell]
    prompt: Push the current branch to origin.
```

- **Any shape:** nodes run in order or side by side; they can join (`join: all` or `any`), branch (`when` an earlier answer matches) and wait (`wait` until a command succeeds).
- **Each node its own agent:** its model, skills, built-in tools and MCP servers.
- **Started on their own:** `every`, `at` (times of day), `watch` (a command), `webhook` (`POST 127.0.0.1:4747/factories/<id>`, its body going to the nodes) and `file`. `repeat` loops a pipeline.
- **Events:** `topic: orders/new` starts a run for each event on that topic, sent by a plugin, another factory's end or `POST 127.0.0.1:4747/events/orders/new`. The event console (**View › Toggle Event Console**, ⌃⌘E) lists the topics and every event, with what each factory did about it.
- **Side by side:** every run has its own execution id (a UUID) and folder, `~/.paw/factories/<id>/<execution-id>/`. Runs of one factory can go at once, each in its own project folder and with its own task.
- **Started from a chat:** ask Paw Agent to run a factory on the project at hand; it starts the run once you confirm, and tells you how it's going.
- **They ask you:** a node can ask a question or wait for you to approve its answer, with a notification; answer in the view or in the node's own session.
- **Watched like a plan:** the graph shows each node's state (failed ones glow red, waiting ones amber), a click shows a node's task and activity, and the timeline shows where the time went. Approvals wait in the view until you answer them.
- **Laid out by hand:** unlock the graph to move its boxes and route its lines: select a line, add elbow points with its + handles, drag a stretch to move it, and undo with ⌘Z.

  <img src="docs/anim/layout.webp" width="720" alt="An unlocked factory graph: a box moved down, a line selected and routed with two right angles from its + handles, then undone and redone">

The full format is in [docs/factories.md](docs/factories.md).

## License

Paw is open source under the [Apache License 2.0](LICENSE). You can use it, change it and share it, also commercially. In short, if you pass on Paw or something built from it:

- **Keep the credit:** include the license and the [NOTICE](NOTICE) file, which names the Paw project and its owner.
- **Say what you changed** in the files you changed.
- **Use a name of your own:** the license doesn't cover the name Paw beyond saying where your version comes from.

Copyright 2026 Ryos.io (Erhan Bagdemir). Versions up to 1.11.0 were released under the MIT License.
