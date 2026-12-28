// What another edition of Paw adds to this one, as src-tauri/src/edition.rs
// for the window. This is Paw as it is: open source, for one computer. Paw
// Enterprise loads scripts of its own after this one and before app.js, and
// puts its answers in place of the ones here (Object.assign).

const edition = {
  name: "Paw",
  /** Its folder, and the port webhooks reach it on (unless settings.json says another). */
  folder: "~/.paw",
  port: 4747,
  /** The GitHub repository whose releases are its updates. */
  updates: "reevik/Paw",
  /** Commands of its own that the background process answers. */
  commands: [],
  /** More of the `paw` object plugins get (JavaScript, in PLUGIN_BOOTSTRAP). */
  pluginApi: "",
  /** A plugin asks for something of the edition's. Answered: true. */
  async pluginCall(_entry, _message, _need) { return false; },
};

// Factories that don't run on this computer (runs_on: substrate). Paw shows
// and edits their files; running them is Paw Enterprise's.
const elsewhere = {
  // ---------- which factory ----------
  /** One without a file here: it's only where it runs. */
  isRemote: (_id) => false,
  /** Its name, without what tells it apart. */
  plainId: (id) => String(id ?? ""),
  /** What its runs and its trigger go by. */
  runsAs: (id) => id,
  /** The factory here that one from elsewhere is a copy of, if there's one. */
  localOf: (id) => id,
  /** What a run of it is compared with. */
  fileOf: (f) => f?.factory,

  // ---------- the list ----------
  init() {},
  /** The background process's answer has come: the factories to list. */
  loaded: (r) => r.factories ?? [],
  /** Triggers that aren't this computer's, by factory. */
  triggers: () => ({}),
  /** More files that are looked at again when you save them: { path, modified }. */
  files: () => [],

  // ---------- the sidebar ----------
  /** What else + makes: { id, label, sub }, and making it. */
  kinds: [],
  async make(_kind, _name) {},
  /** Its sections under the factories here. */
  sections({ theirs, row, head }) {
    if (!theirs.length) return "";
    return `<div class="fa-sec" data-fa-sec="substrate">${head(null, "Substrate")}<div class="sk-empty">${tx("These run in a Kubernetes cluster. That needs Paw Enterprise.")}</div>${theirs.map(row).join("")}</div>`;
  },
  /** Something in those sections matches the filter. */
  matches: (_q) => false,
  rowItems: (_id) => [],
  moreItems: (_x, _y) => [],

  // ---------- its view ----------
  /** How it stands: short (in the list), idle (never run), runs (can it be
   *  started), primary (is that the thing to do), and HTML: where, badge, note. */
  state: (_id) => ({
    short: tx("needs Paw Enterprise"), idle: tx("needs Paw Enterprise"), runs: false, primary: false, failed: "", where: "", badge: "",
    note: `<div class="tk-note"><span>${tx("This factory runs on Substrate, in a Kubernetes cluster. That needs Paw Enterprise. Here you can see it and change its file.")}</span></div>`,
  }),
  /** Texts that differ from a factory's of this computer. */
  words: (_id) => ({
    folder: "Substrate",
    manual: tx("Manual: nothing starts it by itself."),
    notYet: tx("It counts once the factory runs, with Paw Enterprise."),
    topics: "http://<paw>/topics", hooks: "http://<paw>/factories", hookNote: "",
    sandbox: tx("Each node works in a sandbox of its own, new for each run."),
    hint: tx("Click a node to see its task."),
    tools: tx("Paw Agent's built-in tools."),
    changed: null,
    banner: (S) => tx("— factory {id} runs on Substrate, which needs Paw Enterprise. Ask {agent} below to change it.", { id: S.factory.id, agent: S.agent.name }),
  }),
  /** There's no such factory (HTML). Only for one without a file here. */
  missing: (_id) => "",
  button: (_id) => "",
  /** A node's menu: its item instead of Sandbox. */
  nodeItems: (_S, _node, _def) => [],
  /** The side panel: instead of a node (its editor), more on a node, more on a run. */
  sideHtml: (_S, _f, _node) => "",
  nodeHtml: (_S, _run, _def, _node) => "",
  runHtml: (_run) => "",
  /** Clicks, typing and choices in its view. Its own: true. */
  async click(_S, _b, _P, _run) { return false; },
  input: (_S, _key, _value) => false,
  change: (_S, _e, _P) => false,

  // ---------- deleting ----------
  /** Why it can't be deleted here. Only for one without a file here. */
  cantDelete: (_id) => "",
  deleteNote: (_f) => "",

  // ---------- Paw Agent ----------
  /** What a factory file may also say: at the top, for the factory, for a node. */
  format: {
    where: "runs_on: local     # this computer, the default. A file with runs_on: substrate runs in a Kubernetes cluster, which needs Paw Enterprise: leave its runs_on, project, harness and connectors as they are\n",
    factory: "",
    node: "",
  },
  /** The whole prompt, for one without a file here; and what else to say of one with a file. */
  prompt: (_S, _text) => "",
  promptMore: (_S) => "",
};
