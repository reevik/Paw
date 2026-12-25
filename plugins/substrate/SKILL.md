# Substrate

The Substrate tab shows Agent Substrate on a Kubernetes cluster: the worker
pools and their workers, the actors (sandboxes) and whether they run or sleep,
the templates they start from, atespaces, snapshots, and what happened.
Paw factories on a cluster run each node in an actor of its own.

- `substrate__overview`: everything as it is now. An actor's `for` says which
  factory and node it works for. `reserved` is what a worker has set aside
  for its actors, not what they use.
- `substrate__activity`: what happened, newest first; `find` narrows it to a
  name. Substrate keeps no history: Paw notes changes while someone looks
  (`watched_since`), and knows from before only when things were made.

Use them for questions about the cluster ("is a worker free?", "why did that
sandbox crash?", "what's asleep?"). They read only. The user picks the cluster
in the tab. An actor that's asleep is fine: it wakes with the next request.
