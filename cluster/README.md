# Paw factories on Kubernetes (prototype)

Paw designs a factory; the cluster runs it. You apply the factory's YAML as a
`Factory` resource, and the operator runs its graph with one
[Agent Substrate](https://github.com/agent-substrate/substrate) sandbox per
node and run. Paw doesn't have to be open.

- **A node's sandbox** is new for each run. It keeps it for the run's loops and
  retries, and it's deleted when the node is finished with it.
- **A question or an approval puts the sandbox to sleep.** It takes up no
  worker until you answer, then goes on where it was.
- **Files go from node to node with Git.** Each node starts from the commits of
  the nodes it needs. When those conflict, it settles the conflict first.
- **The network is closed**, except for the model and the hosts the factory
  lists.
- **What a sandbox has is in the factory**: packages, a setup command, hosts
  and sign-ins, in its [`harness:`](../docs/factories.md#harness).
- **A crashed sandbox** is replaced by a new one, twice at most. The node then
  starts over from its inputs.

## What's here

| | |
|---|---|
| `node/` | `paw-node`: Paw Agent behind a small HTTP server, in each sandbox |
| `operator/` | `paw-operator`: Paw's factory runner, with sandboxes for its agents |
| `shims/` | stand-ins for the parts of Tauri that Paw's sources name |
| `manifests/`, `images/` | what's installed, and the two images |
| `build.sh`, `deploy.sh` | build for Linux; build, push and install |
| `paw-cluster` | follow and answer runs from a terminal |

`node/src` and `operator/src` link to Paw's own sources, so both run the same code.

## Install

`deploy.sh` expects these to be there already; nothing sets them up yet:

- a Kubernetes 1.37 cluster with the kubectl context `paw`, and Substrate
  (the version in `SUBSTRATE_VERSION`) installed in it;
- a registry at `localhost:5001` that the cluster can also pull from;
- `kubectl` and `kubectl-ate` in `~/.paw-cluster/tools/bin`;
- the Rust target `aarch64-unknown-linux-musl`, Python 3 with pip (`build.sh`
  fetches the linker with it), and at least 5 GB of free disk space. When the
  disk runs full, Docker stops answering.

```bash
./deploy.sh
```

The models are in the ConfigMap in `manifests/operator.yaml`: Ollama on this
machine, and Anthropic with a key from the Secret `anthropic` in `paw-keys`:

```bash
kubectl --context paw -n paw-keys create secret generic anthropic --from-file=key=/path/to/key-file
```

The file holds only the key, with no line break at the end. Substrate's gateway
adds the key to the requests on their way out. The sandbox only has a
placeholder, and the operator can't read the Secret. A new or changed permission
in `manifests/keys-policy.yaml` takes about a minute to arrive.

## Secrets for the nodes

A factory names a sign-in (`harness: { secrets: [github] }`), and the ConfigMap
says what that means: which hosts, which header, and which Secret in `paw-keys`.
`github` is there already. Give it a token (it asks for it, or reads it from a
pipe):

```bash
./paw-cluster secret github
```

Every node that names it can do what the token can, so make one for just the
repositories and rights your factories need. For another service, add an entry
beside `github` in `manifests/operator.yaml`, run `./deploy.sh`, and store its
token with `./paw-cluster secret <name>` (key `token`).

A node's packages are installed once, in a sandbox that reaches only
`package_hosts` (Alpine's by default), and kept as a Substrate tag (`pk-…`) that
the nodes start from. The operator deletes a tag when no factory uses it. They
aren't updated in between: a new node image, or deleting the tag with
`kubectl-ate`, installs them again.

## Run a factory

```bash
kubectl --context paw apply -f examples/greeter.yaml
```
```bash
./paw-cluster run greeter
```
```bash
./paw-cluster watch last
```
```bash
./paw-cluster answer last plan "Ada"
```

`spec.factory` is Paw's own file, as YAML or as text. Beside it:

| | |
|---|---|
| `project: {git, branch, push}` | the project to work on; `push` pushes the result as `paw/<run>` |
| `egress: [host]` | hosts the nodes may reach over HTTPS, besides the harness's |
| `sandbox: {image, cpu, memory}` | every node's sandbox |
| `nodes: {<id>: {image, cpu, memory}}` | a single node's sandbox |

## In Paw's window

In the sidebar's Factories tab, ⋯ › **Connect to a Cluster…** lists kubectl's
contexts. The cluster's factories then have a section of their own there. They
open like local ones: the diagram, each node's session live, questions and
approvals to answer, Run a task, Stop, Retry. A node's panel also says whether
its sandbox is working or asleep.

Paw goes through `kubectl` and keeps no credentials, only the context's name.
Closing or disconnecting Paw doesn't stop anything in the cluster.

**Deploy to cluster**, in the view of a factory on this Mac, puts it there: Paw
says what will be different in the cluster, asks, and writes the `Factory`
resource. Deploying again replaces only `spec.factory`; a project, hosts or
sandbox sizes set on the resource stay. The factory's folder isn't sent, and
nodes that name no model get the one they use here.

To see Substrate itself (workers, sandboxes running or asleep, templates, what
happened), install the **Substrate** plugin in Settings › Plugins and open it
from the new-tab menu. It needs `kubectl-ate`, which Paw also finds in
`~/.paw-cluster/tools/bin`.

## Limits

- Runs that are working when the operator restarts are interrupted. Retry goes
  on from the node that was working.
- No waiting for commands or files, and no file triggers.
- The operator itself has no Git credentials: `project.git` has to be readable
  without them. Nodes can have some (`secrets: [github]`), but their copy of the
  project has no `origin`.
- Paw Agent is the only agent a harness can name.
- A node's own sandbox settings in Paw (what it may write or run) don't apply here.
- The operator's API has no sign-in of its own. Access goes through
  Kubernetes, but any pod in the cluster can reach the service.
- Paw's window shows and runs the cluster's factories, but doesn't change them:
  change the file and deploy or apply it again.
