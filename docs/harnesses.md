# Harnesses

A [factory](factories.md) that runs on **Substrate** gives each of its nodes a sandbox of its own in a Kubernetes cluster. A **harness** is what the agent finds in there: its tools, which come from a Docker image, the hosts it may reach, and what's done in the project before it starts.

A factory that runs **locally** needs none: its nodes use what's installed on your computer.

## A harness of its own

Harnesses live in `~/.paw/harnesses/<name>.yaml`. The file name is the name factories use, in lower-case letters, digits and `-`. In the sidebar's Factories tab they have a section of their own; **+ › New Harness…** makes one, and a click opens its file.

```yaml
# ~/.paw/harnesses/node-tools.yaml
description: Node 22 with pnpm and the GitHub CLI
build:
  from: node:22-alpine            # the image it starts from
  packages: [github-cli]          # packages of that image's Linux
  run: npm install -g pnpm@9      # commands after that
egress: [registry.npmjs.org]      # hosts it may reach over HTTPS
setup: pnpm install               # run in the project before the agent starts
```

Any factory on Substrate can use it, for all nodes or for one:

```yaml
name: Ship it
runs_on: substrate
harness: node-tools
nodes:
  - id: build
    prompt: Fix the failing test.
  - id: note
    harness: basic                # this node has other tools
    needs: [build]
    prompt: Write a release note.
```

`basic` is always there: Alpine Linux with `bash`, `git`, `curl`, `jq`, `python3` and `ripgrep`. A factory that names no harness gets it.

## Where the tools come from

One of these:

| | |
|---|---|
| `image: artifactory.example.com/team/tools:1.4` | an image the cluster **pulls** from its registry |
| `build: { from, packages, run }` | an image the cluster **builds**: packages and commands on top of `from` (left out: `basic`) |
| `build: { dockerfile: … }` | the same with a Dockerfile you write |
| `packages: [github-cli]` | short for `build: { packages: […] }` on top of `basic` |

- **What an image needs:** `bash`, `git` and `tar`, and it has to be for the cluster's processor (arm64 or amd64). Paw's own program isn't part of it: Substrate mounts that beside it, so the same image also works elsewhere. The image's entrypoint isn't used.
- **Packages** are installed with the image's own `apk`, `apt-get`, `dnf` or `microdnf`, so use the names of that Linux: `github-cli` on Alpine, `gh` on Debian.
- **A Dockerfile** can't `COPY` files of yours: the cluster gets only its text. Fetch what it needs in a `RUN`, or build the image yourself and name it with `image`.
- **A private registry** needs a sign-in in the cluster. See [the cluster's README](../cluster/README.md#harness-images).

An image is built once and kept until the harness's `build` changes. A newer image behind the tag in `from`, or newer packages, only come in with **Get ready again** in the harness's menu. A tag in `image` is looked up again for new runs, unless its registry needs a sign-in: then it's kept like a build.

## In the factory's file

A factory can also write its harness in place, or take a named one and add to it:

```yaml
harness:
  use: node-tools
  egress: [api.example.com]       # besides the harness's own hosts
  secrets: [github]               # sign-ins, by the name the cluster knows them by
nodes:
  - id: review
    harness: { setup: "", secrets: [] }   # this node: no setup, no sign-ins
```

- **`setup`** runs once in each new sandbox, with `bash`, after the project is there. When it fails, the node fails and shows its output. What it leaves in the project counts as the node's work, unless `.gitignore` covers it.
- **`egress`** opens hosts: a name (`api.example.com`) or everything one level under it (`*.example.com`). Without it a node reaches only its model. `setup` has the same hosts; a build has the whole network.
- **`secrets`** belong to the factory, never to a harness's own file: sharing a harness doesn't share your access. Whoever runs the cluster sets them up. The gateway adds them to the requests on their way out and the sandbox has only a placeholder, so an agent can use a sign-in but not read it. Never write a secret itself into a file.
- **`agent`** is `paw`, the only one so far.

A node's own `harness` goes over the factory's key by key; an empty list means none. `sandbox: { network: false }` leaves a node only its model, also with `egress` and `secrets`.

To change a node's without opening the file, right-click it in the diagram and choose **Harness**. **Tools** says where they come from: as the factory has it, a harness by name, or an image of the node's own.

## In the cluster

Deploying a factory takes the harnesses it uses along. **Deploy to cluster** in a harness's own menu puts a new version there without a factory; the next runs of every factory that uses it start with it, and runs that are going keep what they have. Paw says who uses it, and asks.

Beside the harness's name the sidebar shows **getting ready…**, **ready** or **couldn't be made ready**. Hover over it, or open its menu, to see why. A run that starts meanwhile waits for it, and fails with the same message when it can't be made ready.

Deleting a harness moves its file to the Trash. What's in the cluster stays: `kubectl -n paw delete harness <name>` removes it there.

In the cluster it's a resource of its own:

```yaml
apiVersion: paw.dev/v1alpha1
kind: Harness
metadata: { name: node-tools, namespace: paw }
spec:
  build: { from: "node:22-alpine", packages: [github-cli] }
```
