# Factories

A factory is a pipeline of agents that you describe once in a YAML file. Paw runs it in the background, so a run keeps going when the window is closed. Each **node** is one agent with its own task, model, skills, tools and MCP servers, or a **wait** that holds the run until something happens: a command succeeds, you approve, a file changes, an alert calls its webhook, or a time of day comes. Triggers start runs; waits resume them.

A factory is one of two kinds, and the sidebar has a section for each:

- **Local:** runs on this computer, in the [sandbox](sandbox.md) of your settings, with what's installed here.
- **Substrate:** runs in a [Kubernetes cluster](../cluster/README.md), each node in a sandbox of its own whose tools come from a [harness](harnesses.md). See [Factories on Substrate](#factories-on-substrate).

Factory files live in `~/.paw/factories/<id>.yaml`: the file name is the factory's **id** (`error-spike`), which webhooks, run folders and `/factory` use; `name` is what you see. The sidebar's **Factories** section lists them. Click one to open it, or press **+** to make a new one of either kind. In a tab, `/factories` lists them and `/factory new <name>` makes one.

To delete a factory, right-click it in the sidebar and choose **Delete factory…**, or type `/factory delete <name>`. Paw asks first, in the tab: **Delete** or **No** (or type `y` / `n`; Esc is no). Then its runs that are going stop, its trigger stops listening and its tabs close. Its file and its run history (`~/.paw/factories/<id>/`) go to the Trash, where Finder's **Put Back** restores them. What you always allowed for it is removed too, so a new factory with the same name starts afresh.

To share factories, or move them to another Mac, export them: right-click one and choose **Export…**, use **⋯ › Export All Factories…** beside the sidebar's **+**, or type `/factory export [name]`. They go into a `.pawfactories` file with their diagram's layout. **⋯ › Import Factories…** (or `/factory import`) brings them in from such a file or from a factory's own `.yaml`. Paw shows what's in the file first and asks; one that's here already can be replaced or kept beside it as a copy. What starts an imported factory on its own (its trigger, or `repeat`) comes in **paused**, since a trigger like `watch` runs commands by itself. Look at it, then **Resume trigger**.

## The factory view

A factory opens in a tab that looks like a plan's:

- **The graph:** nodes in the order they run. A dashed line is a branch: the node after it runs only if the condition holds.
- **Zoom:** the bar in the graph's corner zooms out (−) and in (+), back to **100%** (click the percentage), or to **Fit**, which shows the whole graph and keeps fitting it as the view changes size. ⌘-scroll or a trackpad pinch zooms around the pointer, and ⌘+, ⌘− and ⌘0 zoom the graph while the pointer is over it. Each factory tab remembers its zoom.
- **Layout:** the lock at the left of the zoom bar unlocks the graph. Then you can drag the boxes, and the dots where lines meet a box along its edges (to its top or bottom, say), so the lines run the way you like. Rulers along the view's top and left show where things are. A box you drag snaps to the other boxes' edges and middles, with a guide line showing the alignment, or else to a grid. Hold ⌥ to place it freely. Lines can take your route too. Click a line to select it: it shows in the accent color, the side panel shows the connection (with **Add an elbow point** and **Straighten the line**), and a + sits in the middle of each stretch: click or drag one for an elbow point there. Drag a stretch of a line to move it, parallel to itself (a level stretch up or down, an upright one sideways): elbow points at its ends move along, and where it meets a box a new corner keeps it attached. Click an elbow point to select it; ⌫ removes it. A double-click on a line adds an elbow point, on an elbow removes it, and right-click offers the same. Esc lets go of the selection. ⌘Z undoes a layout change (a box, a line's end, an elbow point, Reset layout) and ⇧⌘Z redoes it, while you're working on the diagram (not typing in the prompt). Elbows snap in line with their neighbours, which makes right angles easy. That goes for a loop's line back too; the repeat line's lane can be dragged up or down. Paw keeps the layout for the factory, beside its runs (`~/.paw/factories/<id>/layout.json`, not in its file), and the graph keeps it when you lock it again. **Reset layout** puts everything back where Paw puts it. A node you add later starts where Paw would put it.
- **Click a node** to see its description, prompt, model, skills, tools, MCP servers and condition. During a run you also see its activity and result. What a node needs from you shows at the top of its side panel: a tool call to allow, a question to answer, or its answer to approve (see [Talking to the nodes](#talking-to-the-nodes)).
- **Open session** opens a node's conversation in a tab: live while it works, and saved once it's done.
- **Run a task** starts a run in the background, in the factory's folder, and picks its first node: when that node talks with you (it asks what to do, or which project), **Open session** opens the conversation. Runs go side by side, so you can start several. **Stop task** stops the run you're looking at. **Retry** and **Skip** work on a failed node. The run picker lists the runs, going and earlier ones, with their folder and execution id.
- **Edit file** opens the YAML file beside the factory: in the Editor plugin if it's on, else in `nvim` in a pane on the right, which closes when you quit it (without nvim: `$VISUAL`, `$EDITOR` or `vi`). The diagram follows when you save. You can also ask Paw Agent in the prompt box below to change the factory, for example "add a node that posts the note to Slack".

## The file

```yaml
name: Error spike responder          # required
runs_on: local                       # local (the default) or substrate
description: Triage error spikes, fix critical ones, write a note.
folder: ~/Developer/my-service       # where the nodes work (default ~)
model: anthropic/claude-sonnet-5-5   # default model for nodes (else Settings' default)
approval: auto                       # for nodes that change files: ask, edits, auto, full
parallel: 2                          # runs triggers may have going at once (default 1)

nodes:
  - id: triage                       # letters, digits, - and _
    title: Classify the spike
    description: Reads the last hour of logs and rates the severity.
    prompt: >
      Read ./logs and classify the spike. End with "severity: critical",
      "severity: high" or "severity: low".
    edits: false                     # only reads
    skills: [log-reading]            # only these skills (default: all)
    mcp: [grafana]                   # only these MCP servers (default: all that are on)

  - id: hotfix
    needs: [triage]                  # runs after triage; gets its answer
    when: { from: triage, matches: "severity: (high|critical)" }   # a branch
    tools: [read, edit, search, shell]   # only these built-in tools
    prompt: Fix the cause triage found.
    timeout: 20m

  - id: settle                       # a wait node
    needs: [hotfix]
    wait: "curl -sf localhost:8080/health"
    every: 30s
    timeout: 10m

  - id: report
    needs: [triage, settle]
    prompt: Write an incident note in docs/incidents/.

  - id: page
    needs: [hotfix, report]
    join: any                        # goes on when the first of them is done
    edits: false
    prompt: Summarize what happened for on-call, in five lines.
```

### Shapes

- **Linear, tree or graph:** a node runs after the nodes in its `needs`, and their answers are its inputs. Nodes that don't need each other run side by side, as many as **Settings › General › Agents at once** allows. Nodes that change files run one at a time in a folder, across all runs.
- **Joins:** `join: all` (the default) waits for every input. `join: any` goes on as soon as the first input is done.
- **Branches:** `when` runs a node only if an earlier node's answer matches `matches`, or doesn't match `not_matches`. Both are regular expressions and ignore case. The node in `from` has to come before it. A node whose condition doesn't hold is skipped, and so is a node whose inputs were all skipped.
- **Waits:** a node with `wait` runs its command every `every` (30s by default) until it succeeds. Its output is passed on like an answer. A `timeout` makes it fail when the time runs out. The command runs in the run's project folder, with `$PAW_RUN_FILES` set to the run's shared files folder (and `$PAW_RUN_DIR` to the run's folder).
- **Wait until:** a `wait` can also hold the run until an event, which resumes it (see below).

### Wait until

A wait node with one of these resumes the run when that happens. Only what happens while the node waits counts: an event from before it began to wait, or one that comes again after it went on, is ignored. So one alert resumes a run once, however often it fires.

```yaml
  - id: go-ahead
    needs: [staging]
    wait: { approval: "Staging looks fine. Release it?" }   # you approve in Paw (or reject: the run stops)
  - id: alert-clear
    needs: [deploy]
    wait: { webhook: s3cret }       # something POSTs to its signal address (true: no secret)
    timeout: 2h
  - id: flag
    wait: { file: deploy/done.flag } # the file, or anything in a folder, changes (relative to the run's folder)
  - id: morning
    wait: { at: "09:00" }           # that time of day comes (several: "09:00, 17:30")
  - id: healthy
    wait: { command: "curl -sf localhost:8080/health" }   # the same as wait: "<command>"
```

- **Approval** shows in the node's side panel like an answer to approve, with the text you gave. Approve to go on, reject to stop the run. You get a notification.
- **Webhook:** `POST http://127.0.0.1:4747/factories/<id>/signal/<node>` resumes every run of the factory waiting at that node (`?run=<execution id>` picks one). The request's body becomes the node's answer, which the nodes after it get. With a secret, it has to come along (`X-Paw-Token` header, or `?token=`). The reply lists the runs it resumed; `409` means no run was waiting there, and the signal was ignored. It works whether or not the factory has a webhook trigger.
- **File** checks every 2 seconds and goes on once the change has been quiet for a moment. The answer says what changed.
- A `timeout` makes any of them fail when the time runs out.
- When Paw restarts, a run that was only waiting (at wait nodes, or for your approval) waits on: a file changed or a time passed meanwhile still counts.
- **Loops:** a node with `loop` sends the run back to an earlier node (or itself) until its answer meets a condition, for at most `max` rounds. See below.

### A node's settings

| Key | What it does |
|---|---|
| `prompt` | The instructions. The agent sees only this, the factory's name and description, and its inputs. |
| `model` | `provider/model`. Defaults to the factory's model, then to Settings' default. |
| `edits` | `false`: the node only reads (Paw Agent's read-only level). |
| `approval` | `ask`, `edits`, `auto`, `plan` or `full`. Overrides the factory's level. |
| `sandbox` | This node's own sandbox, over the factory's. See [Sandbox](#sandbox). |
| `harness` | On Substrate: what this node's sandbox has, over the factory's. See [Harness](#harness). |
| `skills` | Only these skills, by name. |
| `tools` | Only these built-in tools: `read`, `edit`, `write`, `search`, `list`, `shell`. `[]` gives none. |
| `mcp` | Only these MCP servers, by name. |
| `timeout` | Give up after this long (`30s`, `20m`, `1h`). |
| `loop` | Send the run back to an earlier node until this node's answer meets `until`, for at most `max` rounds. |
| `approve` | `true`: when it's done, the run waits for you to approve its answer (you can edit it) or reject it. |

**Right-click a node** in the diagram to see and change the common ones without opening the file: its model, sandbox (default, on, on without network, off; on Substrate its harness instead) and approval level, whether it only reads, and whether its answer waits for your approval. **Default** takes the setting out of the file, so the factory's (or Settings') counts again. Paw changes only that setting in the file; your comments and the rest stay. A run keeps the settings it started with, also when you retry one of its nodes: a change counts from the next run. A wait node runs no agent, so it has none of these.

### Loops

A run goes forward through the nodes, but a node can send it back for another round, like a review that returns the work until it's right:

```yaml
  - id: fix
    needs: [plan]
    prompt: Make the change the plan describes.

  - id: review
    needs: [fix]
    edits: false
    prompt: Review the change. End with "verdict: approved" or "verdict: changes needed".
    loop:
      back_to: fix                              # the node the run goes back to (this node, or one it needs)
      until: { matches: "verdict: approved" }   # done when this node's answer matches (or not_matches)
      max: 3                                    # at most 3 rounds, the first one included (default 3)
      on_max: fail                              # after the last round: fail (default) or continue
```

When the answer doesn't meet `until`, `back_to`, the looping node and every node on the way between them run again; nodes before `back_to` don't. `back_to` gets the looping node's answer as feedback, together with its own answer from the round before. Nodes after the looping node wait until the loop is through. The board draws the loop as a line back to `back_to` with its round, and the timeline shows every round.

### Sandbox

A `sandbox:` section gives the factory's nodes their own [sandbox](sandbox.md): `write` (folders it may also change), `run` (only these programs) and `network` (`true`, `false`, or the programs that may use it). Without it, Settings › Sandbox decides. A node can have a `sandbox:` of its own with the same keys: what it says goes over the factory's, for that node only (`sandbox: { network: false }`, or `sandbox: { enabled: false }` for none). A project's `.paw/sandbox.yaml` can make it stricter.

### Harness

Only for a factory that runs on Substrate: what its nodes' sandboxes have there. `harness: node-tools` names one with a file of its own, and a factory or a node can also write its own in place. All of it is in [Harnesses](harnesses.md). A Local factory uses what's installed, and ignores it.

### Approvals

Nodes run without a window, so pick approval levels that let them work on their own. `auto` (the default for nodes that change files) allows edits inside the folder and safe commands. When a node does need you, it shows **needs you** and a badge in the sidebar. Its approval waits in the factory view until you answer it. **Allow** lets that one call through. **Always allow** remembers it for the factory in the folder its run works in: its other nodes, later rounds and later runs there don't ask again (in another folder they ask once there too). Nodes also get what you allowed for Paw Agent in that folder from a tab (**Always in this folder**). **Settings › Agents › Paw Agent** lists these rules, the factories' marked with their name, and removes them.

## Factories on Substrate

```yaml
name: Ship it
runs_on: substrate
project: { git: "https://github.com/you/app.git", branch: main, push: true }
harness: node-tools
nodes:
  - id: fix
    prompt: Fix the issue in the task.
    harness: { secrets: [github] }
  - id: checks
    needs: [fix]
    wait: "gh pr checks"
    every: 1m
    timeout: 30m
    harness: { secrets: [github] }
```

**+ › New Substrate Factory…** makes one. **Deploy to cluster** in its view puts it into the cluster Paw is connected to (⋯ › **Connect to a Cluster…**), and from then on its view shows the runs there and starts them. Until it's deployed it doesn't run. When you change the file afterwards, the view says **changed since it was deployed**: runs start with what the cluster has until you deploy it again.

What's different from a Local one:

- **`project`** instead of `folder`: a Git repository each run starts from (`branch` left out: its default branch). Without it a run starts with an empty project. `push: true` pushes a finished run's result as the branch `paw/<run>`. A private repository, and `push`, need a sign-in for its host among the nodes' `secrets`.
- **Files go from node to node with Git.** Each node starts on the branch and with the commits of the nodes before it. `origin` is the project's address, so a node with the sign-in can push and open a pull request itself.
- **A command wait** runs in a sandbox of its own with its harness, on the branch and files of the nodes before it. It sleeps between checks that are 20 seconds or more apart.
- **No files or commands of your computer:** a trigger can be `every`, `at`, `webhook` or `topic`, not `file` or `watch`, and a node can't wait for a file.
- **Your skills and MCP servers** aren't there.

To test one on your own computer, deploy it to a cluster that runs there, such as minikube.

**From Local to Substrate:** **Make a Substrate copy** in a Local factory's view writes a second file that runs on Substrate, and leaves the first as it is. Paw says beforehand what won't come along (its folder, a file trigger) and what its nodes name that the harness has to have.

## Starting runs from a chat

Paw Agent in any tab can start factories for you. Say what you want, and it starts the run in the tab's folder (or one you name) with your words as the task:

> Run the SDLC factory on this repo: add a --verbose flag to the CLI.

You confirm before the run starts. **Always** allows that factory from then on, and the `full` level doesn't ask. The tab shows a link to the run. Ask Paw Agent how a run is going and it tells you the state, the node at work, and anything waiting for you. When a node asks you something or waits for your approval, you can answer in the chat too; Paw Agent passes on only what you say.

Without a model: `/factory run <name> [task]` starts a run in the tab's folder.

## Talking to the nodes

A node can need you in three ways. Each time it glows amber, shows **needs you** and a badge in the sidebar, and you get a notification, even with the window closed.

- **A question.** Every agent node has an `ask_user` tool: when it needs a decision or a detail only you have, it asks, with choices when there are a few. The question shows in the node's side panel with a box for your answer (or click a choice). Its agent waits for it, then goes on in the same conversation.
- **Its answer, to approve.** A node with `approve: true` holds the run when it's done. Its answer shows in an editable box: **Approve** passes it on as you left it, **Reject** (with a reason) stops the run, or with a loop sends the node back for another round with your reason as feedback.
- **A tool call, to allow,** when its approval level asks (above).

```yaml
  - id: plan
    prompt: Write an implementation plan for the task.
    edits: false
    approve: true                      # you approve the plan, or reject it with your reasons
    loop: { back_to: plan, max: 3 }    # a rejection sends it back (no until: you decide each round)
```

**Open session** on a node opens its conversation in a tab. While the node works you see it live, and when it asks you something you can answer there too. Once it's done the tab shows its saved conversation (every round). Closing the tab doesn't stop the node.

Nodes are told to ask rather than wait for files. Each run also has its own `files/` folder for the plans and notes its nodes share (below).

**Starting with a conversation.** A factory that needs something from you to start (which project, what to do) doesn't need a form: make its first node ask with `ask_user` until it knows. Press **Run a task**, and the first node is picked; **Open session** opens the conversation with it, or answer its questions in the side panel. A factory that needs nothing from you just runs.

## Triggers

A `trigger` starts runs on its own. Paw's background process watches it, so it works while the window is closed. Combine kinds as you like:

```yaml
trigger:
  every: 15m                     # a run every 15 minutes (the first one 15m after Paw starts)
  at: "09:00, 17:30"             # and at these times of day
  webhook: s3cret                # and when something POSTs here (true: no secret)
  file: ./inbox                  # and when this file or folder changes
```

```yaml
trigger:
  watch: "./check-errors.sh"     # a run when this command starts succeeding…
  every: 2m                      # …checked this often (with watch, every is the check interval)
```

| Kind | Starts a run |
|---|---|
| `every` | every so often |
| `at` | at these times of day (local time) |
| `watch` + `every` | when the command **starts** succeeding: it has to fail before it fires again, so a long error spike starts one run, not one per check. With `fires: each`, every successful check starts a run instead, for a check that succeeds once per new event (a new commit, a new file). The command's output goes to the nodes as the trigger's payload. |
| `webhook` | when something posts to `http://127.0.0.1:4747/factories/<id>`. The request's body goes to the nodes as the trigger's payload, so an alert's JSON reaches them. With a secret, the caller sends it as an `X-Paw-Token` header or `?token=`. `?folder=~/Developer/app` (or an `X-Paw-Folder` header) runs it in that project folder. The reply has the run's execution id: `{"run": "…"}`, or `{"queued": true}`. |
| `file` | when the file, or anything in the folder, changes and then stays quiet for 2 seconds |

For example, Alertmanager or Grafana can post their alerts straight to a factory:

```bash
curl -X POST -H "X-Paw-Token: s3cret" -d @alert.json http://127.0.0.1:4747/factories/error-spike
```

A trigger has one run of a factory going at a time, unless you allow more: **Runs at once** in the trigger section of the factory view (− / +), which writes `parallel` into the file. When it fires with no room, the run is queued and starts when a run ends, so an event that arrives mid-run isn't lost; the view shows how many are queued, with **Allow 2 at once** to let more go. Every webhook call and every `fires: each` event is queued on its own; for a schedule, a watch or a file change, one queued run is enough, so a later one stands in for an earlier one. At most 20 runs are queued per factory (**Settings › General › Queued runs**); beyond that a webhook caller gets `429` (try again later). Queued runs are kept on disk, so a restart doesn't lose them. **Pause trigger** in the factory view stops it from starting runs (Run a task still works), and **Resume trigger** turns it back on. The view shows the next scheduled run, the last check and what the trigger did last.

The webhook listens only on this Mac (127.0.0.1). Port 4747 can be changed in `~/.paw/settings.json`: `"factories": { "webhook_port": 4800 }`.

## Repeat

A run goes once through the nodes. For a pipeline that should start over when it's done, add `repeat`:

```yaml
repeat: true                                  # start again 5s after a run finishes
repeat: { after: 2m, on_failure: continue }   # or wait 2m, and go on even after a failed run
```

A failed run stops the loop unless `on_failure: continue`. **Pause trigger** stops the loop too.

To react to events, a trigger is usually better than a loop with a long wait node: the factory below starts one run per new commit, and nothing sits waiting in between.

```yaml
trigger:
  watch: ./new-commit.sh   # succeeds once for each commit it hasn't seen
  every: 30s
  fires: each
```

## Runs

Every run (an execution) gets an **execution id**, a UUID, and a folder of its own:

```
~/.paw/factories/<factory-id>/<execution-id>/
  run.json              # the run: its copy of the factory, each node's state, answers and activity
  files/                # files the run's nodes share: plans, notes, state (each node is told where)
  nodes/<node-id>/      # each agent node's conversations, scripts and files
```

`run.json` is written while the run goes, so a restart doesn't lose it. The factory view's side panel shows a run's execution id, and **Open its folder** opens it. The last 30 runs of each factory are kept.

A factory can run several times at once, for different projects or tasks: each run works in its own folder (a webhook's `?folder=`, or Paw Agent's `run_factory`) and gets its own task. A factory can also ask in its first node which project a run is for, and pass the answer on to its other nodes through the run's `files/` folder. Runs in different folders change files at the same time; in the same folder they take turns. Run a task always starts a run. Triggers and `repeat` start at most `parallel` at once, and a repeating run starts again in its own folder.
