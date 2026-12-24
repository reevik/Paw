// Scraper: pulls new messages and updates from team tools into one feed in a
// Paw tab, which Paw Agent can read: Slack messages, Confluence (wiki) page
// updates, GitHub pull request review comments, and any scraper you add.
//
//   /scrape                         the feed, in its tab
//   /scrape scrapers                the scrapers there are, and their parameters
//   /scrape add <scraper> [--name n] key=value …
//                                   a source: a scraper with its parameters
//                                   (Paw asks for its token in its own field,
//                                   keeps it in the Keychain and sends it only
//                                   to that host; this plugin never sees it)
//   /scrape sources                 the sources, when each last ran
//   /scrape run [name]              scrape one source, or all of them
//   /scrape refetch [name]          drop its items (all sources': all items) and scrape again
//   /scrape remove <name>           forget a source, its token and its items
//   /scrape define <json>           add a scraper without code (see SKILL.md / README)
//   /scrape undefine <id>           remove such a scraper
//
// A scraper is { id, name, description, params, origin, secret, scrape }:
// see defineScraper below. Each run gets the cursor the last run returned
// (a timestamp, a page token: whatever the scraper needs), so only new items
// come in. Items are kept per source (the newest MAX_ITEMS).

const MAX_ITEMS = 150;          // kept per source (storage is 1 MB per plugin)
const MAX_TEXT = 2000;          // characters of an item's text kept
const MAX_PAGES = 5;            // pages one run may fetch per source
const FONT = "-apple-system, system-ui, sans-serif";
const ROW = 50;
const EVENTS_PER_RUN = 50;     // events a run sends at most
const LINE = 18;                // an open item's line height
// Slack's logo (Feather's slack.svg, 24×24, stroked).
const SLACK_ICON = ["M14.5 10c-.83 0-1.5-.67-1.5-1.5v-5c0-.83.67-1.5 1.5-1.5s1.5.67 1.5 1.5v5c0 .83-.67 1.5-1.5 1.5z", "M20.5 10H19V8.5c0-.83.67-1.5 1.5-1.5s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z", "M9.5 14c.83 0 1.5.67 1.5 1.5v5c0 .83-.67 1.5-1.5 1.5S8 21.33 8 20.5v-5c0-.83.67-1.5 1.5-1.5z", "M3.5 14H5v1.5c0 .83-.67 1.5-1.5 1.5S2 16.33 2 15.5 2.67 14 3.5 14z", "M14 14.5c0-.83.67-1.5 1.5-1.5h5c.83 0 1.5.67 1.5 1.5s-.67 1.5-1.5 1.5h-5c-.83 0-1.5-.67-1.5-1.5z", "M15.5 19H14v1.5c0 .83.67 1.5 1.5 1.5s1.5-.67 1.5-1.5-.67-1.5-1.5-1.5z", "M10 9.5C10 8.67 9.33 8 8.5 8h-5C2.67 8 2 8.67 2 9.5S2.67 11 3.5 11h5c.83 0 1.5-.67 1.5-1.5z", "M8.5 5H10V3.5C10 2.67 9.33 2 8.5 2S7 2.67 7 3.5 7.67 5 8.5 5z"];

// ---------- the scraper registry ----------

const scrapers = new Map();

/**
 * Registers a scraper. To add your own in code, call this below the examples:
 *
 *   defineScraper({
 *     id: "my-tool",                       // lowercase letters, digits, -
 *     topic: "my-tool",                    // optional: the topic new items go to as events (default: id)
 *     name: "My tool",
 *     description: "What it brings in.",
 *     params: {                            // what /scrape add takes (key=value)
 *       base: { description: "The API's address", default: "https://api.example.com" },
 *       project: { description: "Which project", required: true },
 *     },
 *     origin: (p) => p.base,               // where requests (and the token) go
 *     secret: { label: "My tool token", detail: "Where to make one.", scheme: "Bearer" },
 *                                          // or null: no token
 *     async scrape({ params, cursor, http }) {
 *       // http(pathOrUrl, { method, headers, body, query }) → parsed JSON; a
 *       // path is relative to origin, and the token goes in Authorization.
 *       const r = await http("/events", { query: { project: params.project, since: cursor } });
 *       return {
 *         items: r.events.map((e) => ({ id: e.id, title: e.title, text: e.body,
 *           author: e.user, time: e.created_at, url: e.link, kind: "event" })),
 *         cursor: r.events.length ? r.events[r.events.length - 1].created_at : cursor,
 *       };
 *     },
 *   });
 *
 * An item is { id (unique in the source), time (ISO, or ms), title, text,
 * author, url, kind, meta (any small JSON) }; id and time are required.
 */
function defineScraper(s) {
  if (!s || !/^[a-z0-9][a-z0-9-]{0,39}$/.test(s.id || "")) throw new Error("A scraper's id is lowercase letters, digits and -");
  if (typeof s.scrape !== "function") throw new Error(`Scraper ${s.id} has no scrape()`);
  if (typeof s.origin !== "function") throw new Error(`Scraper ${s.id} has no origin()`);
  if (s.topic != null && !/^[a-z0-9._-]+(\/[a-z0-9._-]+)*$/.test(s.topic)) throw new Error(`Scraper ${s.id}: topic “${s.topic}” isn't a topic (like slack or team/alerts)`);
  scrapers.set(s.id, { params: {}, secret: null, description: "", name: s.id, ...s });
}

const iso = (t) => new Date(t).toISOString();
const daysAgo = (d) => Date.now() - Number(d || 1) * 86400e3;

// Slack: a channel's messages (conversations.history), with a bot or user
// token that has channels:history (groups:history for private channels).
// Ids in messages (<@U…>, <#C…>, <!subteam^S…>) become names: users:read,
// channels:read (groups:read) and usergroups:read let it look them up; without
// them the id stays.

// Names looked up, kept between runs: { "<token's secret>|U123": "Ann" }.
const slackNames = new Map();
let slackNamesLoaded = false, slackNamesDirty = false;
async function slackNamesLoad() {
  if (slackNamesLoaded) return;
  slackNamesLoaded = true;
  for (const [k, v] of Object.entries((await paw.storage.get("slack-names")) || {})) slackNames.set(k, v);
}
async function slackNamesSave() {
  if (!slackNamesDirty) return;
  slackNamesDirty = false;
  // The newest 2000: names are small, the 1 MB storage is mostly items.
  const keep = [...slackNames].slice(-2000);
  await paw.storage.set("slack-names", Object.fromEntries(keep)).catch((e) => console.error("scraper storage", e));
}

/** Looks up Slack names for one run; an id it can't look up stays an id. */
function slackResolver(http, scope) {
  const pending = new Map();
  const problems = new Set(); // why a lookup failed: "users:read missing", …
  const ask = async (path, query) => {
    const r = await http(path, { query });
    if (!r.ok) problems.add(r.error === "missing_scope" ? `the token lacks ${r.needed || "a scope"}` : `${path.slice(1)}: ${r.error}`);
    return r;
  };
  let groups = null; // usergroups.list, once per run
  const cached = (kind, id, fetch) => {
    const key = scope + "|" + id;
    if (slackNames.has(key)) return Promise.resolve(slackNames.get(key));
    if (!pending.has(key)) pending.set(key, fetch().then((name) => {
      if (name) { slackNames.set(key, name); slackNamesDirty = true; }
      return name || id;
    }, () => id));
    return pending.get(key);
  };
  return {
    user: (id) => cached("user", id, async () => {
      const r = await ask("/users.info", { user: id });
      const u = r.user || {};
      return u.profile?.display_name || u.real_name || u.profile?.real_name || u.name;
    }),
    bot: (id) => cached("bot", id, async () => (await ask("/bots.info", { bot: id })).bot?.name),
    channel: (id) => cached("channel", id, async () => (await ask("/conversations.info", { channel: id })).channel?.name),
    group: (id) => cached("group", id, async () => {
      groups ??= ask("/usergroups.list", { include_disabled: true }).then((r) => r.usergroups || [], () => []);
      const g = (await groups).find((x) => x.id === id);
      return g && (g.handle || g.name);
    }),
    problems,
  };
}

const unescapeSlack = (t) => t.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");

/** Slack's markup as plain text: <@U…> → @Ann, <#C…|x> → #x, <url|label> → label. */
async function slackText(text, names, links = []) {
  const parts = [], re = /<([^<>]+)>/g;
  let last = 0, m;
  while ((m = re.exec(text))) {
    parts.push(text.slice(last, m.index));
    last = re.lastIndex;
    const [ref, label] = m[1].split("|");
    if (ref[0] === "@") parts.push(label ? "@" + label : names.user(ref.slice(1)).then((n) => "@" + n));
    else if (ref[0] === "#") parts.push(label ? "#" + label : names.channel(ref.slice(1)).then((n) => "#" + n));
    else if (ref.startsWith("!subteam^")) parts.push(label ? (label[0] === "@" ? label : "@" + label) : names.group(ref.slice(9)).then((n) => "@" + n));
    else if (ref[0] === "!") parts.push("@" + (label || ref.slice(1).split("^")[0]));
    else {
      if (/^(https?:|mailto:)/i.test(ref)) links.push({ text: label || ref.replace(/^mailto:/, ""), url: unescapeSlack(ref) });
      parts.push(label || ref.replace(/^mailto:/, ""));
    }
  }
  parts.push(text.slice(last));
  return unescapeSlack((await Promise.all(parts)).join(""));
}

defineScraper({
  id: "slack",
  name: "Slack messages",
  description: "New messages in a Slack channel.",
  icon: SLACK_ICON,
  params: {
    channel: { description: "The channel's id (C0123…: in Slack, the channel's details, at the bottom)", required: true },
    days: { description: "How far back the first run goes, in days", default: "1" },
    base: { description: "Slack's API", default: "https://slack.com/api" },
  },
  origin: (p) => p.base,
  secret: { label: "Slack token (xoxb-… or xoxp-…)", detail: "A Slack app's token with channels:history (and groups:history for private channels), with the app added to the channel. For names instead of ids: users:read, channels:read (groups:read), usergroups:read.", scheme: "Bearer" },
  async scrape({ params, cursor, http, source }) {
    await slackNamesLoad();
    const names = slackResolver(http, source);
    const channelName = await names.channel(params.channel);
    const oldest = cursor || String(daysAgo(params.days) / 1000);
    const raw = [];
    let page = null, newest = cursor;
    for (let n = 0; n < MAX_PAGES; n++) {
      const r = await http("/conversations.history", { query: { channel: params.channel, oldest, limit: 200, cursor: page } });
      if (!r.ok) throw new Error("Slack: " + (r.error || "failed"));
      for (const m of r.messages || []) {
        if (m.subtype === "channel_join" || m.subtype === "channel_leave") continue;
        raw.push(m);
        if (!newest || Number(m.ts) > Number(newest)) newest = m.ts;
      }
      page = r.response_metadata?.next_cursor;
      if (!page || !r.has_more) break;
    }
    const items = await Promise.all(raw.map(async (m, links = []) => ({
      id: m.ts, time: Number(m.ts) * 1000, kind: "message",
      title: channelName === params.channel ? undefined : "#" + channelName,
      author: m.user_profile?.display_name || m.user_profile?.real_name || m.username || m.bot_profile?.name
        || (m.user ? await names.user(m.user) : m.bot_id ? await names.bot(m.bot_id) : ""),
      text: await slackText(m.text || "", names, (links = [])),
      links,
      url: `https://slack.com/archives/${params.channel}/p${String(m.ts).replace(".", "")}`,
      meta: m.reply_count ? { replies: m.reply_count } : undefined,
    })));
    await slackNamesSave();
    const warning = names.problems.size ? "Some ids stay ids: " + [...names.problems].join("; ") : null;
    return { items, cursor: newest, warning };
  },
});

// Confluence: pages created or changed in a space (CQL search), Cloud or
// Server/Data Center.
defineScraper({
  id: "confluence",
  name: "Wiki (Confluence) updates",
  description: "Pages created or changed in a Confluence space.",
  params: {
    base: { description: "Confluence's address (Cloud: https://you.atlassian.net/wiki)", required: true },
    space: { description: "The space's key (empty: every space)", default: "" },
    days: { description: "How far back the first run goes, in days", default: "7" },
    auth: { description: "Bearer (a personal access token) or Basic (Cloud: base64 of email:api-token)", default: "Bearer" },
  },
  origin: (p) => p.base,
  secret: { label: "Confluence token", detail: "Server/Data Center: a personal access token (Profile › Personal access tokens). Cloud: auth=Basic, and paste base64 of you@example.com:<API token>.", scheme: (p) => (/^basic$/i.test(p.auth) ? "Basic" : "Bearer") },
  async scrape({ params, cursor, http }) {
    const since = new Date(cursor ? Number(cursor) : daysAgo(params.days));
    const pad = (x) => String(x).padStart(2, "0");
    const when = `${since.getFullYear()}/${pad(since.getMonth() + 1)}/${pad(since.getDate())} ${pad(since.getHours())}:${pad(since.getMinutes())}`;
    const cql = `lastmodified >= "${when}"` + (params.space ? ` and space = "${params.space}"` : "") + " and type in (page, blogpost) order by lastmodified asc";
    const items = [];
    let newest = cursor ? Number(cursor) : 0;
    for (let start = 0, n = 0; n < MAX_PAGES; n++, start += 50) {
      const r = await http("/rest/api/content/search", { query: { cql, limit: 50, start, expand: "version,space" } });
      for (const c of r.results || []) {
        const t = Date.parse(c.version?.when) || Date.now();
        if (cursor && t <= Number(cursor)) continue; // CQL works in minutes
        items.push({
          id: `${c.id}@${c.version?.number ?? 0}`, time: t, kind: c.type,
          title: c.title, author: c.version?.by?.displayName || "",
          text: c.version?.message || (c.version?.number === 1 ? "created" : `version ${c.version?.number}`),
          url: c._links?.webui ? params.base.replace(/\/+$/, "") + c._links.webui : undefined,
          meta: { space: c.space?.key },
        });
        newest = Math.max(newest, t);
      }
      if (!r._links?.next) break;
    }
    return { items, cursor: newest ? String(newest) : cursor };
  },
});

// GitHub: review comments on a repository's pull requests (the comments on
// lines of a diff), GitHub.com or Enterprise.
defineScraper({
  id: "github-pr-comments",
  name: "GitHub PR review comments",
  description: "Review comments on a repository's pull requests.",
  params: {
    repo: { description: "owner/name", required: true },
    days: { description: "How far back the first run goes, in days", default: "7" },
    base: { description: "GitHub's API (Enterprise: https://github.example.com/api/v3)", default: "https://api.github.com" },
  },
  origin: (p) => p.base,
  secret: { label: "GitHub token", detail: "A fine-grained token with Pull requests: Read on the repository (or a classic token with repo).", scheme: "Bearer" },
  async scrape({ params, cursor, http }) {
    if (!/^[\w.-]+\/[\w.-]+$/.test(params.repo)) throw new Error("repo is owner/name");
    const since = cursor || iso(daysAgo(params.days));
    const items = [];
    let newest = cursor;
    for (let page = 1; page <= MAX_PAGES; page++) {
      const r = await http(`/repos/${params.repo}/pulls/comments`, {
        query: { since, sort: "updated", direction: "asc", per_page: 100, page },
        headers: { Accept: "application/vnd.github+json" },
      });
      for (const c of r || []) {
        if (cursor && c.updated_at <= cursor) continue;
        const pr = (c.pull_request_url || "").split("/").pop();
        items.push({
          id: `${c.id}@${c.updated_at}`, time: c.updated_at, kind: "review comment",
          title: `#${pr} ${c.path}${c.line ? ":" + c.line : ""}`,
          author: c.user?.login || "", text: c.body || "", url: c.html_url,
          meta: { pr: Number(pr), path: c.path, line: c.line, reply_to: c.in_reply_to_id },
        });
        if (!newest || c.updated_at > newest) newest = c.updated_at;
      }
      if (!r || r.length < 100) break;
    }
    return { items, cursor: newest };
  },
});

// ---------- scrapers without code: a JSON spec ----------
//
// {
//   "id": "jira-updates", "name": "Jira updates", "description": "…",
//   "params": { "base": { "required": true }, "jql": { "default": "project = X" } },
//   "origin": "{base}",
//   "secret": { "label": "Jira token", "scheme": "Bearer" },   // or null
//   "request": { "url": "{base}/rest/api/2/search", "method": "GET",
//                "query": { "jql": "{jql} AND updated >= -{days}d", "fields": "summary,updated,reporter" } },
//   "items": "issues",                                  // where the list is in the answer
//   "map": { "id": "key", "time": "fields.updated", "title": "{key} {fields.summary}",
//            "author": "fields.reporter.displayName", "url": "{base}/browse/{key}" },
//   "cursor": "time"                                    // optional: the newest item's time is the
// }                                                     // next cursor, older items are dropped
//
// In strings, {name} is a parameter, {cursor} the last cursor ("" at first);
// in map, a bare value is a path in the item (a.b.0.c) and {path} fills in
// paths. A spec only reaches the origin it names, with the token it asked for.

const get = (o, path) => String(path).split(".").reduce((v, k) => (v == null ? v : v[k]), o);
const fill = (s, vars) => String(s).replace(/\{([\w.]+)\}/g, (_, k) => { const v = get(vars, k); return v == null ? "" : String(v); });

function fromSpec(spec) {
  if (!spec || typeof spec !== "object") throw new Error("A spec is a JSON object");
  for (const k of ["id", "origin", "request", "items", "map"]) if (!spec[k]) throw new Error(`The spec has no “${k}”`);
  if (!spec.map.id || !spec.map.time) throw new Error("The spec's map needs id and time");
  const pick = (item, expr, vars) => (/\{/.test(expr) ? fill(expr, { ...vars, ...item }) : get(item, expr));
  return {
    id: spec.id, name: spec.name || spec.id, description: spec.description || "", custom: true, spec,
    params: spec.params || {},
    origin: (p) => fill(spec.origin, p),
    secret: spec.secret ? { label: spec.secret.label || spec.id + " token", detail: spec.secret.detail || "", scheme: spec.secret.scheme ?? "Bearer" } : null,
    async scrape({ params, cursor, http }) {
      const vars = { ...params, cursor: cursor || "" };
      const q = Object.fromEntries(Object.entries(spec.request.query || {}).map(([k, v]) => [k, fill(v, vars)]));
      const body = spec.request.body == null ? undefined : JSON.parse(fill(JSON.stringify(spec.request.body), vars));
      const r = await http(fill(spec.request.url, vars), { method: spec.request.method || "GET", query: q, body, headers: spec.request.headers });
      const list = get(r, spec.items);
      if (!Array.isArray(list)) throw new Error(`“${spec.items}” isn't a list in the answer`);
      let items = list.map((it) => {
        const o = {};
        for (const [k, expr] of Object.entries(spec.map)) o[k] = pick(it, expr, vars);
        return o;
      });
      let next = cursor;
      if (spec.cursor === "time") {
        if (cursor) items = items.filter((i) => Date.parse(i.time) > Date.parse(cursor));
        for (const i of items) if (!next || Date.parse(i.time) > Date.parse(next)) next = iso(Date.parse(i.time));
      } else if (spec.cursor) next = get(r, spec.cursor) ?? cursor;
      return { items, cursor: next };
    },
  };
}

// ---------- sources and their runs ----------

// sources: { name: { scraper, params, secret } }; "data:<name>": { cursor, items, last, error, added }
let sources = null, defs = null;
async function load() {
  if (sources) return;
  sources = (await paw.storage.get("sources")) || {};
  defs = (await paw.storage.get("defs")) || {};
  for (const [id, spec] of Object.entries(defs)) {
    try { if (!scrapers.has(id) || scrapers.get(id).custom) scrapers.set(id, fromSpec(spec)); }
    catch (e) { console.error("scraper spec " + id, e); }
  }
}
const data = new Map();
async function dataOf(name) {
  if (!data.has(name)) data.set(name, (await paw.storage.get("data:" + name)) || { cursor: null, items: [] });
  return data.get(name);
}

function cleanName(n) {
  const s = String(n || "").toLowerCase().replace(/[^a-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 30);
  if (!s) throw new Error("A source's name is letters, digits, - and _");
  return s;
}
function originOf(u) {
  const url = new URL(u);
  if (!/^https?:$/.test(url.protocol)) throw new Error("Only http and https");
  return url;
}

/** The http() a scraper gets: JSON in and out, the source's token in Authorization. */
function httpFor(sc, src) {
  const base = originOf(sc.origin(src.params));
  const root = base.href.replace(/\/+$/, "");
  return async (pathOrUrl, opts = {}) => {
    const url = new URL(/^https?:\/\//i.test(pathOrUrl) ? pathOrUrl : root + (pathOrUrl.startsWith("/") ? "" : "/") + pathOrUrl);
    if (url.origin !== base.origin) throw new Error(`${sc.id} may only reach ${base.origin}`);
    for (const [k, v] of Object.entries(opts.query || {})) if (v != null && v !== "") url.searchParams.set(k, String(v));
    const headers = { Accept: "application/json", ...(opts.headers || {}) };
    if (src.secret && sc.secret) {
      const scheme = typeof sc.secret.scheme === "function" ? sc.secret.scheme(src.params) : sc.secret.scheme;
      headers.Authorization = (scheme ? scheme + " " : "") + "{{secret:" + src.secret + "}}";
    }
    const r = await paw.http.request(url.href, { method: opts.method || "GET", headers, body: opts.body ?? null });
    if (r.status === 401 || r.status === 403) throw new Error(`${url.host} refused the token (HTTP ${r.status}): /scrape add again for a new one`);
    let j = null;
    try { j = r.text ? JSON.parse(r.text) : null; } catch {}
    if (!r.ok) throw new Error(`${url.host}: ${(j && (j.message || j.error)) || r.text.slice(0, 200) || "HTTP " + r.status}`);
    if (j == null && r.text) throw new Error(`${url.host} didn't answer with JSON`);
    return j;
  };
}

function normalize(it, source, sc) {
  const time = typeof it.time === "number" ? it.time : Date.parse(it.time);
  if (it.id == null || !Number.isFinite(time)) return null;
  const s = (v, n) => (v == null ? undefined : String(v).slice(0, n));
  return {
    id: String(it.id), source, scraper: sc.id, time: iso(time),
    kind: s(it.kind, 40), title: s(it.title, 300), author: s(it.author, 100),
    text: s(it.text, MAX_TEXT), url: s(it.url, 500),
    meta: it.meta && JSON.stringify(it.meta).length < 1000 ? it.meta : undefined,
    links: linksOf(it),
  };
}

/** An item's links, to click in the feed: the ones its scraper gave
 *  ({ text, url }) and the bare ones in its text; the newest 20. */
function linksOf(it) {
  const out = [], seen = new Set();
  const add = (text, url) => {
    url = String(url || "").replace(/[).,;:!?'"]+$/, "");
    if (!/^(https?:\/\/|mailto:)/i.test(url) || seen.has(url) || url.length > 500) return;
    seen.add(url); out.push({ text: String(text || url).slice(0, 200), url });
  };
  if (Array.isArray(it.links)) for (const l of it.links) add(l && l.text, l && l.url);
  for (const m of String(it.text || "").matchAll(/https?:\/\/[^\s<>"]+/g)) add(null, m[0]);
  return out.length ? out.slice(0, 20) : undefined;
}

/** Saves a source (its token already asked for) and runs it once. */
async function saveSource(name, scId, params, secret) {
  const prev = sources[name];
  sources[name] = { scraper: scId, params, secret };
  if (!prev || prev.scraper !== scId || JSON.stringify(prev.params) !== JSON.stringify(params)) {
    data.set(name, { cursor: null, items: [] });
    await paw.storage.set("data:" + name, null);
  }
  await paw.storage.set("sources", sources);
  try { const r = await runSource(name); return ` First run: ${r.added} items.`; }
  catch (e) { return ` First run failed: ${e.message}`; }
}

const running = new Set();
async function runSource(name) {
  await load();
  const src = sources[name];
  if (!src) throw new Error(`No source “${name}”`);
  const sc = scrapers.get(src.scraper);
  if (!sc) throw new Error(`Source “${name}” uses scraper “${src.scraper}”, which isn't there any more`);
  if (running.has(name)) return { name, added: 0, busy: true };
  running.add(name); redrawAll();
  const d = await dataOf(name);
  try {
    const backfill = d.cursor == null; // a new source, or refetch: what's old isn't news
    const out = await sc.scrape({ params: src.params, cursor: d.cursor, http: httpFor(sc, src), source: name });
    const seen = new Set(d.items.map((i) => i.id));
    const fresh = (out?.items || []).map((i) => normalize(i, name, sc)).filter((i) => i && !seen.has(i.id));
    d.items = [...d.items, ...fresh].sort((a, b) => (a.time < b.time ? 1 : -1)).slice(0, MAX_ITEMS);
    if (out && out.cursor !== undefined) d.cursor = out.cursor;
    if (!backfill) await announce(sc, fresh);
    d.last = iso(Date.now()); d.error = null; d.added = fresh.length; d.warning = out?.warning ? String(out.warning).slice(0, 300) : null;
    return { name, added: fresh.length, warning: d.warning };
  } catch (e) {
    d.last = iso(Date.now()); d.error = e.message;
    throw e;
  } finally {
    running.delete(name);
    await paw.storage.set("data:" + name, d).catch((e) => console.error("scraper storage", e));
    redrawAll();
  }
}
/** New items as events on the scraper's topic (its id unless it sets topic:
 *  "slack" for Slack messages), oldest first, so factories with
 *  trigger: { topic: slack } start a run per message. Not on a source's first
 *  run or a refetch (that's the past, not news); at most EVENTS_PER_RUN. */
async function announce(sc, fresh) {
  if (typeof paw.events?.emit !== "function" || !fresh.length) return;
  const topic = sc.topic || sc.id;
  for (const it of fresh.slice(0, EVENTS_PER_RUN).reverse()) {
    const { links, ...data } = it;
    await paw.events.emit(topic, { ...data, links }).catch((e) => console.error("scraper event", e.message));
  }
}
async function runAll(only) {
  await load();
  const names = only ? [cleanName(only)] : Object.keys(sources);
  const res = await Promise.all(names.map((n) => runSource(n).catch((e) => ({ name: n, error: e.message }))));
  return res;
}
const runSummary = (res) => res.map((r) => r.error ? `- **${r.name}**: ✗ ${r.error}` : `- **${r.name}**: ${r.busy ? "already running" : r.added + " new"}${r.warning ? " (⚠ " + r.warning + ")" : ""}`).join("\n");

async function allItems({ source, since, query, limit } = {}) {
  await load();
  let out = [];
  for (const n of Object.keys(sources)) if (!source || n === source) out.push(...(await dataOf(n)).items);
  if (since) { const t = Date.parse(since); if (Number.isFinite(t)) out = out.filter((i) => Date.parse(i.time) >= t); }
  if (query) { const q = query.toLowerCase(); out = out.filter((i) => [i.title, i.text, i.author, i.kind].some((v) => v && v.toLowerCase().includes(q))); }
  out.sort((a, b) => (a.time < b.time ? 1 : -1));
  return limit ? out.slice(0, limit) : out;
}
async function sourceList() {
  await load();
  return Promise.all(Object.entries(sources).map(async ([name, s]) => {
    const d = await dataOf(name);
    return { name, scraper: s.scraper, params: s.params, items: d.items.length, last: d.last || null, error: d.error || null, warning: d.warning || null, running: running.has(name) };
  }));
}

// ---------- the feed tab ----------

const tabs = new Set();
const redrawAll = () => { for (const t of tabs) t.refresh(); };

class FeedTab {
  constructor(ctx) {
    this.ctx = ctx; this.g = ctx.canvas.getContext("2d");
    this.w = ctx.width; this.h = ctx.height; this.dpr = ctx.dpr;
    this.filter = ctx.state?.filter || ""; this.scroll = 0; this.sel = -1; this.items = [];
    this.open = new Set(); // ids (source|id) of the items shown whole
    tabs.add(this);
    ctx.setTitle("Scraper");
    ctx.setPlaceholder("Filter the feed…");
    ctx.setActions([{ id: "run", label: "Scrape all", title: "Scrape every source now" }]);
    ctx.on("resize", ({ width, height, dpr }) => { this.w = width; this.h = height; this.dpr = dpr; this.draw(); });
    ctx.on("action", ({ id }) => {
      if (id === "run") runAll().then(() => this.refresh());
    });
    ctx.on("input", ({ text }) => { this.filter = text.trim(); this.scroll = 0; ctx.setState({ filter: this.filter }); this.refresh(); });
    ctx.on("wheel", ({ dy }) => { this.scroll += dy; this.draw(); });
    ctx.on("pointer", ({ type, y }) => {
      if (type !== "pointerdown" || y < 30) return;
      const at = y + this.scroll - 30, i = this.rowAt(at);
      if (i < 0) return;
      const r = this.rows[i], dy = at - r.y;
      this.sel = i;
      if (!r.lines || dy < 24) return this.toggle(i); // the header opens or closes it
      const l = r.lines[Math.floor((dy - 24) / LINE)];
      if (l?.link) {
        if (typeof paw.ui.openLink !== "function") this.ctx.setStatus("This Paw can't open links from plugins yet: " + l.link);
        else paw.ui.openLink(l.link).catch((e) => this.ctx.setStatus("✗ " + e.message));
      }
      this.draw();
    });
    ctx.on("pointer", ({ type, y }) => {
      if (type !== "pointermove") return;
      const at = y + this.scroll - 30, i = y < 30 ? -1 : this.rowAt(at), r = this.rows?.[i];
      const dy = r ? at - r.y : 0;
      const link = r?.lines && dy >= 24 && r.lines[Math.floor((dy - 24) / LINE)]?.link;
      const c = !r ? "" : link || !r.lines || dy < 24 ? "pointer" : "";
      if (c !== this.cursor) { this.cursor = c; ctx.setCursor(c); }
    });
    ctx.on("key", ({ key }) => {
      const n = this.items.length;
      if (!n) return;
      if (key === "ArrowDown" || key === "j") this.sel = Math.min(n - 1, this.sel + 1);
      else if (key === "ArrowUp" || key === "k") this.sel = Math.max(0, this.sel - 1);
      else if ((key === "Enter" || key === " ") && this.sel >= 0) return this.toggle(this.sel);
      else if (key === "Escape") { this.open.clear(); }
      else return;
      this.reveal(this.sel); this.draw();
    });
    ctx.on("close", () => { tabs.delete(this); });
    ctx.tool("sources", () => sourceList());
    ctx.tool("items", async ({ source, since, query, limit }) =>
      (await allItems({ source, since, query, limit: Math.min(Number(limit) || 50, 200) })));
    ctx.tool("run", async ({ source }) => { const r = await runAll(source); this.refresh(); return r; });
    this.refresh();
  }
  keyOf(it) { return it.source + "|" + it.id; }
  /** Opens or closes an item: closed it is two lines, open its whole text. */
  toggle(i) {
    const k = this.keyOf(this.items[i]);
    if (this.open.has(k)) this.open.delete(k); else this.open.add(k);
    this.reveal(i); this.draw();
  }
  /** Each item's height and wrapped lines, for the current width. */
  layout() {
    const g = this.g, tw = this.w - 52;
    g.font = `13px ${FONT}`;
    const rows = [];
    let y = 0;
    for (const it of this.items) {
      let h = ROW, lines = null;
      if (this.open.has(this.keyOf(it))) {
        lines = [];
        if (it.title) lines.push({ t: it.title, bold: true });
        for (const l of wrap(g, it.text || "", tw)) lines.push({ t: l });
        for (const l of it.links || []) lines.push({ t: "↗ " + (l.text === l.url ? l.url : `${l.text} — ${l.url}`), link: l.url });
        if (it.url) lines.push({ t: "↗ Open in " + (scrapers.get(it.scraper)?.name || "its app"), link: it.url });
        h = 30 + lines.length * LINE + 10;
      }
      rows.push({ y, h, lines }); y += h;
    }
    this.rows = rows; this.total = y;
    return rows;
  }
  rowAt(y) {
    const rows = this.rows || this.layout();
    return rows.findIndex((r) => y >= r.y && y < r.y + r.h);
  }
  reveal(i) {
    const r = (this.rows || this.layout())[i];
    if (!r) return;
    this.layout();
    const r2 = this.rows[i], view = this.h - 30;
    if (r2.y < this.scroll) this.scroll = r2.y;
    else if (r2.y + Math.min(r2.h, view) > this.scroll + view) this.scroll = r2.y + Math.min(r2.h, view) - view;
  }
  async refresh() {
    this.items = await allItems({ query: this.filter });
    const srcs = await sourceList();
    const busy = srcs.filter((s) => s.running).length, bad = srcs.filter((s) => s.error).length;
    this.ctx.setStatus(`${srcs.length} sources · ${this.items.length} items` + (busy ? ` · scraping ${busy}…` : "") + (bad ? ` · ${bad} failed` : "") + (srcs.find((s) => s.warning) ? " · ⚠ " + srcs.find((s) => s.warning).warning : ""));
    this.srcs = srcs;
    this.draw();
  }
  draw() {
    const { g, w, h, dpr } = this, th = this.ctx.theme || {};
    const fg = th.fg || "#ddd", dim = th.dim || "#888", accent = th.accent || "#6af";
    g.canvas.width = Math.round(w * dpr); g.canvas.height = Math.round(h * dpr);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    g.textBaseline = "top";
    // The sources, in a line at the top.
    g.font = `12px ${FONT}`;
    let x = 12;
    for (const s of this.srcs || []) {
      const label = `${s.running ? "⟳ " : s.error ? "✗ " : s.warning ? "⚠ " : "● "}${s.name}`;
      g.fillStyle = s.error ? "#e5534b" : s.running ? accent : s.warning ? "#d29922" : dim;
      g.fillText(label, x, 9); x += g.measureText(label).width + 16;
    }
    if (!this.srcs?.length) { g.fillStyle = dim; g.fillText("No sources yet: /scrape add slack channel=C0123…", 12, 9); }
    g.save(); g.beginPath(); g.rect(0, 30, w, h - 30); g.clip();
    const rows = this.layout();
    this.scroll = Math.max(0, Math.min(this.scroll, Math.max(0, this.total - h + 30)));
    for (let i = 0; i < this.items.length; i++) {
      const r = rows[i], y = 30 + r.y - this.scroll;
      if (y + r.h < 30) continue;
      if (y > h) break;
      const it = this.items[i];
      if (i === this.sel) { g.fillStyle = accent; g.globalAlpha = 0.15; g.fillRect(0, y, w, r.h); g.globalAlpha = 1; }
      const icon = iconOf(it.scraper), tx = icon ? 40 : 12;
      if (icon) drawIcon(g, icon, 12, y + 13, 20, fg);
      g.font = `11px ${FONT}`; g.fillStyle = dim;
      g.fillText((r.lines ? "▾ " : "▸ ") + fit(g, [it.source, it.kind, it.author, new Date(it.time).toLocaleString()].filter(Boolean).join(" · "), w - tx - 24), tx, y + 8);
      if (r.lines) {
        r.lines.forEach((l, n) => {
          g.font = `${l.bold ? "600 " : ""}13px ${FONT}`; g.fillStyle = l.link ? accent : fg;
          g.fillText(fit(g, l.t, w - tx - 12), tx, y + 26 + n * LINE);
        });
      } else {
        g.font = `13px ${FONT}`; g.fillStyle = fg;
        const line = [it.title, it.text].filter(Boolean).join(" — ").replace(/\s+/g, " ");
        g.fillText(fit(g, line, w - tx - 12), tx, y + 25);
      }
      g.fillStyle = dim; g.globalAlpha = 0.2; g.fillRect(12, y + r.h - 1, w - 24, 1); g.globalAlpha = 1;
    }
    g.restore();
  }
}
/** A scraper's icon: SVG path strings on a 24×24 grid, as Path2Ds. */
const icons = new Map();
function iconOf(scId) {
  if (!icons.has(scId)) {
    const d = scrapers.get(scId)?.icon;
    let p = null;
    try { p = Array.isArray(d) && d.length ? d.map((x) => new Path2D(String(x))) : null; } catch {}
    icons.set(scId, p);
  }
  return icons.get(scId);
}
function drawIcon(g, paths, x, y, size, color) {
  g.save();
  g.translate(x, y); g.scale(size / 24, size / 24);
  g.strokeStyle = color; g.lineWidth = 2; g.lineCap = "round"; g.lineJoin = "round";
  for (const p of paths) g.stroke(p);
  g.restore();
}
/** Text in lines that fit max (its own line breaks kept; long words cut). */
function wrap(g, text, max) {
  const out = [];
  for (const para of text.split("\n")) {
    let line = "";
    for (const word of para.split(/(\s+)/)) {
      if (!word) continue;
      const next = line + word;
      if (!line || g.measureText(next).width <= max) { line = next; }
      else { out.push(line.trimEnd()); line = word.trimStart(); }
      while (g.measureText(line).width > max && line.length > 1) {
        let n = line.length - 1;
        while (n > 1 && g.measureText(line.slice(0, n)).width > max) n--;
        out.push(line.slice(0, n)); line = line.slice(n);
      }
    }
    out.push(line);
  }
  return out;
}
function fit(g, s, max) {
  if (g.measureText(s).width <= max) return s;
  let lo = 0, hi = s.length;
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (g.measureText(s.slice(0, m) + "…").width <= max) lo = m; else hi = m - 1; }
  return s.slice(0, lo) + "…";
}

paw.tab("feed", { label: "Scraper", placeholder: "Filter the feed…" }, (ctx) => new FeedTab(ctx));
async function openFeed() {
  if (tabs.size) { redrawAll(); return; }
  await paw.openTab("feed", { title: "Scraper", split: "right" });
}

// ---------- the command ----------

/** a b="c d" e=f → ["a", "b=c d", "e=f"] */
function words(s) {
  const out = []; const re = /(\S+?=)?"((?:[^"\\]|\\.)*)"|\S+/g; let m;
  while ((m = re.exec(s))) out.push(m[2] != null ? (m[1] || "") + m[2].replace(/\\(.)/g, "$1") : m[0]);
  return out;
}
function scraperHelp(sc) {
  const ps = Object.entries(sc.params).map(([k, p]) => `\`${k}=\`${p.required ? " (required)" : p.default != null && p.default !== "" ? ` (default ${p.default})` : ""}: ${p.description || ""}`);
  return `- **${sc.id}**${sc.custom ? " (defined)" : ""}: ${sc.description || sc.name}` + (ps.length ? "\n  " + ps.join("\n  ") : "");
}

paw.command("scrape", {
  description: "scrape Slack, the wiki, GitHub PR comments… into a feed: /scrape add <scraper> key=value, /scrape run",
  usage: "[scrapers | sources | add <scraper> [--name n] k=v… | run [name] | refetch [name] | remove <name> | define <json> | undefine <id>]",
}, async (args) => {
  await load();
  const a = String(args || "").trim();
  const [cmd, ...rest] = words(a);
  if (!cmd) { await openFeed(); return ""; }
  if (cmd === "scrapers") return [...scrapers.values()].map(scraperHelp).join("\n");
  if (cmd === "sources") {
    const l = await sourceList();
    if (!l.length) return "No sources yet: `/scrape add <scraper> key=value …` (`/scrape scrapers` lists them).";
    return l.map((s) => `- **${s.name}** (${s.scraper}): ${s.items} items, ${s.last ? "last run " + new Date(s.last).toLocaleString() : "never run"}${s.error ? ` — ✗ ${s.error}` : ""}${s.warning ? ` — ⚠ ${s.warning}` : ""}`).join("\n");
  }
  if (cmd === "add") {
    const sc = scrapers.get(rest[0]);
    if (!sc) return `No scraper “${rest[0] || ""}”. There are: ${[...scrapers.keys()].map((k) => "`" + k + "`").join(", ")}`;
    const ni = rest.indexOf("--name");
    const params = {};
    for (const [k, p] of Object.entries(sc.params)) if (p.default != null) params[k] = String(p.default);
    rest.slice(1).forEach((w, i) => {
      if (ni >= 0 && (i + 1 === ni || i + 1 === ni + 1)) return;
      const eq = w.indexOf("=");
      if (eq < 1) throw new Error(`“${w}”: parameters are key=value`);
      const k = w.slice(0, eq);
      if (!sc.params[k]) throw new Error(`${sc.id} has no parameter “${k}” (it has ${Object.keys(sc.params).join(", ")})`);
      params[k] = w.slice(eq + 1);
    });
    for (const [k, p] of Object.entries(sc.params)) if (p.required && !params[k]) throw new Error(`${sc.id} needs ${k}=… (${p.description || ""})`);
    const name = cleanName(ni >= 0 ? rest[ni + 1] : sc.id + "-" + (params.channel || params.repo || params.space || "1"));
    const origin = originOf(sc.origin(params)).origin;
    const secret = sc.secret ? "src-" + name : null;
    if (secret) {
      const ok = await paw.http.askSecret(secret, origin, { label: sc.secret.label, detail: sc.secret.detail });
      if (!ok) return "No token was given: the source isn't added.";
    }
    const first = await saveSource(name, sc.id, params, secret);
    await openFeed();
    return `✓ Source **${name}** (${sc.name}) at ${origin}.${first} \`/scrape run ${name}\` brings in what's new.`;
  }
  if (cmd === "run") {
    if (!Object.keys(sources).length) return "No sources yet: `/scrape add <scraper> …`.";
    const res = await runAll(rest[0]);
    return runSummary(res);
  }
  if (cmd === "refetch") {
    // Forgets a source's items and cursor (not its token), then scrapes it
    // again from the start (its days=…).
    const names = rest[0] ? [cleanName(rest[0])] : Object.keys(sources);
    if (!names.length) return "No sources yet: `/scrape add <scraper> …`.";
    for (const n of names) {
      if (!sources[n]) return `No source “${rest[0]}”.`;
      if (running.has(n)) return `“${n}” is being scraped: try again in a moment.`;
    }
    for (const n of names) {
      data.set(n, { cursor: null, items: [] });
      await paw.storage.set("data:" + n, null);
    }
    redrawAll();
    return runSummary(await runAll(rest[0] ? names[0] : undefined));
  }
  if (cmd === "remove") {
    const n = cleanName(rest[0]);
    if (!sources[n]) return `No source “${rest[0] || ""}”.`;
    if (sources[n].secret) await paw.http.forgetSecret(sources[n].secret).catch(() => {});
    delete sources[n]; data.delete(n);
    await paw.storage.set("sources", sources);
    await paw.storage.set("data:" + n, null);
    redrawAll();
    return `Source “${n}”, its token and its items are gone.`;
  }
  if (cmd === "define") {
    const json = a.slice(a.indexOf("define") + 6).trim();
    let spec;
    try { spec = JSON.parse(json); } catch (e) { throw new Error("The spec isn't valid JSON: " + e.message); }
    if (scrapers.has(spec.id) && !scrapers.get(spec.id).custom) throw new Error(`“${spec.id}” is a built-in scraper: choose another id`);
    const sc = fromSpec(spec);
    if (!/^[a-z0-9][a-z0-9-]{0,39}$/.test(sc.id)) throw new Error("A scraper's id is lowercase letters, digits and -");
    scrapers.set(sc.id, sc);
    defs[sc.id] = spec;
    await paw.storage.set("defs", defs);
    return `✓ Scraper **${sc.id}** defined:\n${scraperHelp(sc)}\n\nAdd a source with \`/scrape add ${sc.id} …\`.`;
  }
  if (cmd === "undefine") {
    const id = rest[0];
    if (!defs[id]) return `No defined scraper “${id || ""}” (built-in ones stay).`;
    const used = Object.entries(sources).filter(([, s]) => s.scraper === id).map(([n]) => n);
    if (used.length) return `Sources use it: ${used.join(", ")}. \`/scrape remove\` them first.`;
    delete defs[id]; scrapers.delete(id);
    await paw.storage.set("defs", defs);
    return `Scraper “${id}” is gone.`;
  }
  return "Usage: `/scrape [scrapers | sources | add <scraper> [--name n] k=v… | run [name] | refetch [name] | remove <name> | define <json> | undefine <id>]`";
});
