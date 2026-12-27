# Paw factories on Kubernetes (prototype)

Paw designs a factory; the cluster runs it. The factory's YAML goes in as a
`Factory` resource (Paw's **Deploy to cluster** does that), and the operator runs its graph with one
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
- **What a sandbox has comes from a [harness](../docs/harnesses.md)**: any Docker
  image, pulled or built in the cluster, with the hosts it may reach. It's a
  resource of its own (`Harness`), so factories can share it.
- **A crashed sandbox** is replaced by a new one, twice at most. The node then
  starts over from its inputs.

## What's here

| | |
|---|---|
| `node/` | `paw-node`: Paw Agent behind a small HTTP server, in each sandbox |
| `operator/` | `paw-operator`: Paw's factory runner, with sandboxes for its agents |
| `shims/` | stand-ins for the parts of Tauri that Paw's sources name |
| `manifests/`, `images/` | what's installed, and the three images: the operator, `paw-node`, and the harness `basic` |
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

## Harness images

Substrate starts a sandbox from an image with its digest. The operator looks up
an `image:`'s digest in its registry, and has a `build:` built by a Job in the
namespace `paw-builds`: [BuildKit](https://github.com/moby/buildkit) without
root, which pushes the result to the cluster's own registry (`builds` in the
ConfigMap: `push` is that registry as a build reaches it, `pull` as Substrate
does). `paw-node` isn't in the image. Substrate mounts it beside it.

```bash
kubectl --context paw -n paw get harnesses
```

A registry that wants a sign-in needs one Secret, which only the builds have:

```bash
kubectl --context paw -n paw-builds create secret docker-registry paw-registry --docker-server=artifactory.example.com --docker-username=<user> --docker-password=<token>
```

An image from such a registry is copied to the cluster's own once, with the same
Job, so Substrate itself needs no sign-in for it.

Builds reach the whole network, unlike the sandboxes. BuildKit without root needs
`seccomp` and AppArmor off for its pod, which is why builds have a namespace of
their own. The operator doesn't delete old images from the registry.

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

`spec.factory` is Paw's own file, as YAML or as text; its `project` is the one to
work on. Beside it:

| | |
|---|---|
| `project: {git, branch, push}` | the project, when the file names none |
| `egress: [host]` | hosts the nodes may reach over HTTPS, besides the harness's |
| `sandbox: {image, cpu, memory}` | every node's sandbox; `image` (with its digest) goes before the harness's |
| `nodes: {<id>: {image, cpu, memory}}` | a single node's sandbox |

## In Paw's window

In the sidebar's Factories tab, ⋯ › **Connect to a Cluster…** lists kubectl's
contexts. The section **Substrate** then has the cluster's factories, together with
the ones of yours that aren't deployed yet. They open like local ones: the diagram, each node's session live, questions and
approvals to answer, Run a task, Stop, Retry. A node's panel also says whether
its sandbox is working or asleep.

Paw goes through `kubectl` and keeps no credentials, only the context's name.
Closing or disconnecting Paw doesn't stop anything in the cluster.

**Deploy to cluster**, in the view of a factory with `runs_on: substrate`, puts it
there: Paw says what will be different, asks, and writes the `Factory` resource
and those of the harnesses it uses. Deploying again replaces only
`spec.factory`; hosts or sandbox sizes set on the resource stay. Nodes that name
no model get the one they use here. When the operator can't use what it gets (a
harness is missing, say), the factory's view says why.

To see Substrate itself (workers, sandboxes running or asleep, templates, what
happened), install the **Substrate** plugin in Settings › Plugins and open it
from the new-tab menu. It needs `kubectl-ate`, which Paw also finds in
`~/.paw-cluster/tools/bin`.

## Limits

- Runs that are working when the operator restarts are interrupted. Retry goes
  on from the node that was working.
- No waiting for files, and no triggers that watch files or commands.
- A private project is cloned, and `push` done, with the sign-in a node of the
  factory has for its host (`secrets: [github]`), over HTTPS only.
- Paw Agent is the only agent a harness can name.
- A node's own sandbox settings in Paw (what it may write or run) don't apply here.
- The operator's API has no sign-in of its own. Access goes through
  Kubernetes, but any pod in the cluster can reach the service.
- Paw's window shows and runs the cluster's factories, but doesn't change them:
  change the file and deploy or apply it again.
