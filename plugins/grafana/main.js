// Grafana: your Grafana dashboards in a Paw tab, drawn here from Grafana's own
// data (no iframe: Grafana won't be framed, and Paw's window wouldn't let it).
//
//   /grafana setup <url>        the instance; Paw asks for a service account
//                               token in its own field (kept in the Keychain,
//                               sent only to that host; this plugin never sees it)
//   /grafana setup <url> --no-token   an instance that lets anyone in
//   /grafana setup <url> --name prod  several instances: each has a name
//                               (default: from the host) and its own token
//   /grafana instances          the instances; /grafana use <name> switches
//   /grafana                    the dashboards, in the Grafana tab
//   /grafana <words | uid | link>   find one and show it (a link picks its
//                               instance; <name>:<dashboard> picks one too)
//   /grafana logout [name]      forget an instance and its token
//
// Requests go through paw.http (Paw's backend makes them: no CORS, http and
// localhost work too). A dashboard: GET /api/dashboards/uid/<uid>; each panel's
// queries: POST /api/ds/query, as Grafana's own frontend does. The panels are
// laid out on the dashboard's 24-column grid and drawn on the tab's canvas:
// time series, stat, gauge, bar gauge, bar chart, pie chart, table, text, logs;
// anything else gets a placeholder with its type.

const SECRET = "token"; // the first instance's (and 1.3's) token; others: token-<name>
const FONT = "-apple-system, system-ui, sans-serif";
const CELL = 30, GAP = 8;               // Grafana's grid: 30px rows, 8px margins
const PAD = 10, BAR = 34;               // around the grid; the variables bar
const ZOOMS = [0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

// ---------- settings and requests ----------

// Instances: { name: { url, auth, secret } }, one of them current. `config`
// is the current one ({ name, url, auth, secret }) or null.
let instances = null, current = null, config = null;
async function loadConfig() {
  if (instances) return config;
  instances = (await paw.storage.get("instances")) || null;
  current = (await paw.storage.get("current")) || null;
  if (!instances) {
    instances = {};
    const old = await paw.storage.get("config"); // 1.3: one instance
    if (old && old.url) {
      current = nameFor(old.url);
      instances[current] = { url: old.url, auth: !!old.auth, secret: SECRET };
      await saveInstances();
      await paw.storage.set("config", null);
    }
  }
  pickCurrent(current);
  return config;
}
function pickCurrent(name) {
  if (!instances[name]) name = Object.keys(instances)[0] || null;
  current = name;
  config = name ? { name, ...instances[name] } : null;
}
async function saveInstances() {
  await paw.storage.set("instances", instances);
  await paw.storage.set("current", current);
}
/** A name from a URL's host: grafana.example.com → grafana-example-com (first label if that's unique enough). */
function nameFor(url) {
  const host = new URL(url).hostname.toLowerCase();
  const n = host.replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 30) || "grafana";
  return n;
}
function cleanName(n) {
  const s = String(n || "").toLowerCase().replace(/[^a-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 30);
  if (!s) throw new Error("An instance's name is letters, digits, - and _");
  return s;
}
/** The instance a name, or a link to it, means. */
function instanceFor(what) {
  const s = String(what || "").trim();
  if (!s || !instances) return null;
  if (instances[s.toLowerCase()]) return s.toLowerCase();
  if (/^https?:\/\//i.test(s)) {
    const hits = Object.entries(instances).filter(([, i]) => s.toLowerCase().startsWith(i.url.toLowerCase()));
    hits.sort((a, b) => b[1].url.length - a[1].url.length);
    if (hits.length) return hits[0][0];
  }
  return null;
}
async function useInstance(name) {
  if (name === current) return;
  pickCurrent(name);
  await saveInstances();
  for (const t of tabs) { t.list = null; t.filter = ""; t.st.uid = null; t.start(); }
}
const instanceList = () => Object.entries(instances || {}).map(([name, i]) => ({ name, url: i.url, current: name === current }));

// Feather's folder outline on the canvas, size px wide, in color.
const FOLDER_PATH = "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z";
function drawFolder(g, x, y, size, color) {
  if (typeof Path2D === "undefined") return;
  g.save(); g.translate(x, y); g.scale(size / 24, size / 24);
  g.strokeStyle = color; g.lineWidth = 2; g.lineJoin = "round"; g.lineCap = "round";
  g.stroke(new Path2D(FOLDER_PATH)); g.restore();
}

// Toolbar icons (Feather, MIT).
const ICONS = {
  "search": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line></svg>`,
  "settings": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"></circle><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"></path></svg>`,
  "clock": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"></circle><polyline points="12 6 12 12 16 14"></polyline></svg>`,
  "folder": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"></path></svg>`,
  "zoom-out": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line><line x1="8" y1="11" x2="14" y2="11"></line></svg>`,
  "zoom-in": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line><line x1="11" y1="8" x2="11" y2="14"></line><line x1="8" y1="11" x2="14" y2="11"></line></svg>`,
};

// The plugin's settings (⚙ in the tab), for every Grafana tab:
//  layout: when panels would get narrower than minWidth, "wrap" them onto new
//          lines, "scroll" (keep the dashboard's grid, wider than the tab, scrolled
//          sideways), or "grid" (the dashboard's grid squeezed into the tab);
//  theme:  one of THEMES.
//  aspect: true keeps panels' proportions as the dashboard has them at REF_W
//          wide (heights grow and shrink with widths); false: Grafana's fixed
//          30 px grid rows, whatever the width.
const DEFAULT_PREFS = { layout: "wrap", minWidth: 300, theme: "paw", aspect: true };
const REF_W = 1600;
let prefs = { ...DEFAULT_PREFS };
const prefsReady = paw.storage.get("prefs").then((p) => { prefs = { ...DEFAULT_PREFS, ...(p || {}) }; applyTheme(); }).catch((e) => console.error("grafana prefs", e));
async function setPrefs(change) {
  prefs = { ...prefs, ...change };
  applyTheme();
  await paw.storage.set("prefs", prefs);
  for (const t of tabs) { t.scrollX = 0; t.draw(); }
}

function normalizeUrl(u) {
  let s = String(u || "").trim();
  if (!s) throw new Error("Give Grafana's address: /grafana setup https://grafana.example.com");
  if (!/^https?:\/\//i.test(s)) s = (/^(localhost|127\.|\[::1\])/.test(s) ? "http://" : "https://") + s;
  const url = new URL(s);
  // A dashboard link works too: its instance is what's before /d/.
  let path = url.pathname.replace(/\/(d|d-solo|dashboards|explore|login)(\/.*)?$/, "").replace(/\/+$/, "");
  return url.origin + path;
}

class GrafanaError extends Error {}

async function api(path, opts = {}) {
  const c = await loadConfig();
  if (!c) throw new GrafanaError("Grafana isn't set up: run /grafana setup <url>");
  const headers = { Accept: "application/json", ...(opts.headers || {}) };
  if (c.auth) headers.Authorization = "Bearer {{secret:" + (c.secret || SECRET) + "}}";
  const r = await paw.http.request(c.url + path, { method: opts.method || "GET", headers, body: opts.body ?? null });
  if (r.status === 401) throw new GrafanaError("Grafana didn't take the token (401): run /grafana setup " + c.url + " --name " + c.name + " for a new one");
  if (r.status === 403) throw new GrafanaError("The token may not do that (403): " + path.split("?")[0]);
  let data = null;
  try { data = r.text ? JSON.parse(r.text) : null; } catch {}
  if (!r.ok) {
    const why = (data && (data.message || data.error)) || r.text.slice(0, 200) || "HTTP " + r.status;
    const e = new GrafanaError(`${why} (HTTP ${r.status})`);
    e.data = data; e.status = r.status;
    throw e;
  }
  if (data == null && r.text) throw new GrafanaError("Grafana answered with something that isn't JSON: is " + c.url + " Grafana?");
  return data;
}

const dashLink = (uid) => (config ? `${config.url}/d/${uid}` : "");

async function search(query, limit = 100) {
  const list = await api(`/api/search?type=dash-db&limit=${limit}&query=${encodeURIComponent(query || "")}`);
  return (list || []).map((d) => ({ uid: d.uid, title: d.title, folder: d.folderTitle || "General", tags: d.tags || [], url: config.url + (d.url || "/d/" + d.uid) }));
}

/** A uid, a link (with its time range and variables) or words of a title → { uid, from?, to?, vars? }. */
async function resolveDashboard(what) {
  const s = String(what || "").trim();
  if (!s) throw new Error("Which dashboard?");
  if (/^https?:\/\//i.test(s)) {
    const u = new URL(s);
    const m = u.pathname.match(/\/d(?:-solo)?\/([^/]+)/);
    if (!m) throw new Error("That link isn't a dashboard's (…/d/<uid>/…)");
    const vars = {};
    for (const [k, v] of u.searchParams) if (k.startsWith("var-")) (vars[k.slice(4)] ||= []).push(v);
    return { uid: m[1], from: u.searchParams.get("from") || undefined, to: u.searchParams.get("to") || undefined, vars, refresh: u.searchParams.get("refresh") || undefined };
  }
  const hits = await search(s, 50);
  const exact = hits.find((d) => d.uid === s) || hits.find((d) => d.title.toLowerCase() === s.toLowerCase());
  if (exact) return { uid: exact.uid };
  if (hits.length === 1) return { uid: hits[0].uid };
  if (/^[A-Za-z0-9_-]{6,40}$/.test(s) && !hits.length) return { uid: s };
  const e = new Error(hits.length ? `${hits.length} dashboards match “${s}”` : `No dashboard matches “${s}”`);
  e.hits = hits;
  throw e;
}

// ---------- time ----------

const UNIT_MS = { s: 1e3, m: 6e4, h: 36e5, d: 864e5, w: 6048e5, M: 2592e6, y: 31536e6 };

function startOf(d, u, end) {
  const x = new Date(d);
  if (u === "y") { x.setMonth(0, 1); x.setHours(0, 0, 0, 0); if (end) x.setFullYear(x.getFullYear() + 1); }
  else if (u === "M") { x.setDate(1); x.setHours(0, 0, 0, 0); if (end) x.setMonth(x.getMonth() + 1); }
  else if (u === "w") { x.setHours(0, 0, 0, 0); x.setDate(x.getDate() - ((x.getDay() + 6) % 7)); if (end) x.setDate(x.getDate() + 7); }
  else if (u === "d") { x.setHours(0, 0, 0, 0); if (end) x.setDate(x.getDate() + 1); }
  else if (u === "h") { x.setMinutes(0, 0, 0); if (end) x.setHours(x.getHours() + 1); }
  else if (u === "m") { x.setSeconds(0, 0); if (end) x.setMinutes(x.getMinutes() + 1); }
  else if (u === "s") { x.setMilliseconds(0); if (end) x.setSeconds(x.getSeconds() + 1); }
  return end ? x.getTime() - 1 : x.getTime();
}

/** Grafana's time syntax (now-6h, now-1d/d, epoch ms, ISO) → ms. */
function parseTime(s, end, now = Date.now()) {
  s = String(s ?? "").trim();
  if (/^\d{10,}$/.test(s)) return Number(s);
  if (!s.startsWith("now")) {
    const t = Date.parse(s);
    if (isNaN(t)) throw new Error(`“${s}” isn't a time (now-6h, now/d, 2025-01-31T10:00:00Z…)`);
    return t;
  }
  let t = now, rest = s.slice(3);
  const re = /^([+-])(\d+)([smhdwMy])|^\/([smhdwMy])/;
  while (rest) {
    const m = re.exec(rest);
    if (!m) throw new Error(`“${s}” isn't a time (now-6h, now/d…)`);
    if (m[4]) t = startOf(t, m[4], end);
    else if (m[3] === "M" || m[3] === "y") { const d = new Date(t); const n = (m[1] === "-" ? -1 : 1) * Number(m[2]); m[3] === "M" ? d.setMonth(d.getMonth() + n) : d.setFullYear(d.getFullYear() + n); t = d.getTime(); }
    else t += (m[1] === "-" ? -1 : 1) * Number(m[2]) * UNIT_MS[m[3]];
    rest = rest.slice(m[0].length);
  }
  return t;
}

const RANGES = [
  ["now-5m", "Last 5 minutes"], ["now-15m", "Last 15 minutes"], ["now-30m", "Last 30 minutes"], ["now-1h", "Last 1 hour"],
  ["now-3h", "Last 3 hours"], ["now-6h", "Last 6 hours"], ["now-12h", "Last 12 hours"], ["now-24h", "Last 24 hours"],
  ["now-2d", "Last 2 days"], ["now-7d", "Last 7 days"], ["now-30d", "Last 30 days"], ["now-90d", "Last 90 days"],
  ["now/d", "Today", "now/d"], ["now-1d/d", "Yesterday", "now-1d/d"], ["now/w", "This week", "now/w"],
];
const REFRESHES = ["", "5s", "10s", "30s", "1m", "5m", "15m", "30m", "1h"];

const pad2 = (n) => String(n).padStart(2, "0");
const fmtDate = (t, withDate = true, withSec = false) => {
  const d = new Date(t);
  const hm = `${pad2(d.getHours())}:${pad2(d.getMinutes())}${withSec ? ":" + pad2(d.getSeconds()) : ""}`;
  return withDate ? `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${hm}` : hm;
};
function rangeText(from, to) {
  const known = RANGES.find((r) => r[0] === from && (r[2] || "now") === to);
  if (known) return known[1];
  if (/^now/.test(from) && to === "now") return `${from} → now`;
  try { return `${fmtDate(parseTime(from, false))} → ${fmtDate(parseTime(to, true))}`; } catch { return `${from} → ${to}`; }
}
const durText = (ms) => {
  const s = ms / 1000;
  return s < 120 ? `${Math.round(s)}s` : s < 7200 ? `${Math.round(s / 60)}m` : s < 172800 ? `${Math.round(s / 3600)}h` : `${Math.round(s / 86400)}d`;
};
const parseDur = (s) => { const m = /^(\d+)(ms|s|m|h|d|w)$/.exec(String(s || "")); return m ? Number(m[1]) * (m[2] === "ms" ? 1 : UNIT_MS[m[2]]) : 0; };

// ---------- units and numbers ----------

const SI = ["", "K", "M", "B", "T"];
const BIN = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
const DEC = ["B", "kB", "MB", "GB", "TB", "PB"];

function autoDecimals(v) {
  const a = Math.abs(v);
  return a === 0 || a >= 100 ? 0 : a >= 10 ? 1 : a >= 1 ? 2 : a >= 0.01 ? 3 : 4;
}
const fix = (v, d) => {
  const s = v.toFixed(d ?? autoDecimals(v));
  return d == null && s.includes(".") ? s.replace(/\.?0+$/, "") : s;
};
function scaled(v, steps, base, names, d, space = " ") {
  let i = 0;
  while (Math.abs(v) >= base && i < names.length - 1) { v /= base; i++; }
  return fix(v, d) + (names[i] ? space + names[i] : "");
}
function duration(v, unitMs, d) {
  const ms = v * unitMs, a = Math.abs(ms);
  if (a < 1) return fix(ms * 1000, d) + " µs";
  if (a < 1000) return fix(ms, d) + " ms";
  if (a < 6e4) return fix(ms / 1e3, d) + " s";
  if (a < 36e5) return fix(ms / 6e4, d) + " min";
  if (a < 864e5) return fix(ms / 36e5, d) + " hour";
  if (a < 6048e5) return fix(ms / 864e5, d) + " day";
  return fix(ms / 6048e5, d) + " week";
}

/** A value as Grafana shows it with the field's unit and decimals. */
function formatValue(v, unit, decimals) {
  if (v == null || (typeof v === "number" && isNaN(v))) return "No data";
  if (typeof v !== "number") return String(v);
  const d = decimals == null || decimals === "" || decimals === "auto" ? undefined : Number(decimals);
  unit = unit || "short";
  switch (unit) {
    case "none": return fix(v, d);
    case "short": return scaled(v, 0, 1000, SI, d);
    case "percent": return fix(v, d) + "%";
    case "percentunit": return fix(v * 100, d) + "%";
    case "bytes": case "decbytes": return unit === "bytes" ? scaled(v, 0, 1024, BIN, d) : scaled(v, 0, 1000, DEC, d);
    case "kbytes": return scaled(v * 1024, 0, 1024, BIN, d);
    case "mbytes": return scaled(v * 1048576, 0, 1024, BIN, d);
    case "bits": return scaled(v, 0, 1000, ["b", "kb", "Mb", "Gb", "Tb"], d);
    case "Bps": case "binBps": return scaled(v, 0, unit === "Bps" ? 1000 : 1024, (unit === "Bps" ? DEC : BIN).map((u) => u + "/s"), d);
    case "bps": return scaled(v, 0, 1000, ["b/s", "kb/s", "Mb/s", "Gb/s", "Tb/s"], d);
    case "ns": return duration(v, 1e-6, d);
    case "µs": case "us": return duration(v, 1e-3, d);
    case "ms": return duration(v, 1, d);
    case "s": return duration(v, 1e3, d);
    case "m": return duration(v, 6e4, d);
    case "h": return duration(v, 36e5, d);
    case "d": return duration(v, 864e5, d);
    case "reqps": return scaled(v, 0, 1000, SI, d) + " req/s";
    case "rps": return scaled(v, 0, 1000, SI, d) + " rd/s";
    case "wps": return scaled(v, 0, 1000, SI, d) + " wr/s";
    case "iops": return scaled(v, 0, 1000, SI, d) + " io/s";
    case "ops": case "opm": return scaled(v, 0, 1000, SI, d) + (unit === "ops" ? " ops/s" : " ops/min");
    case "hertz": return scaled(v, 0, 1000, ["Hz", "kHz", "MHz", "GHz"], d);
    case "celsius": return fix(v, d) + "°C";
    case "fahrenheit": return fix(v, d) + "°F";
    case "watt": return scaled(v, 0, 1000, ["W", "kW", "MW", "GW"], d);
    case "currencyUSD": return "$" + scaled(v, 0, 1000, SI, d, "");
    case "currencyEUR": return "€" + scaled(v, 0, 1000, SI, d, "");
    case "dateTimeAsIso": case "dateTimeAsSystem": return fmtDate(v, true, true);
    case "dateTimeFromNow": return durText(Date.now() - v) + " ago";
    case "bool": return v ? "true" : "false";
  }
  if (unit.startsWith("suffix:")) return fix(v, d) + unit.slice(7);
  if (unit.startsWith("prefix:")) return unit.slice(7) + fix(v, d);
  if (unit.startsWith("currency")) return scaled(v, 0, 1000, SI, d) + " " + unit.slice(8);
  return scaled(v, 0, 1000, SI, d) + (/^[a-z%/]{1,12}$/i.test(unit) ? " " + unit : "");
}

// ---------- colors ----------

const CLASSIC = ["#7EB26D", "#EAB839", "#6ED0E0", "#EF843C", "#E24D42", "#1F78C1", "#BA43A9", "#705DA0", "#508642", "#CCA300",
  "#447EBC", "#C15C17", "#890F02", "#0A437C", "#6D1F62", "#584477", "#B7DBAB", "#F4D598", "#70DBED", "#F9BA8F", "#F29191", "#82B5D8", "#E5A8E2", "#AEA2E0"];
const NAMED = {
  green: "#73BF69", "dark-green": "#37872D", "semi-dark-green": "#56A64B", "light-green": "#96D98D", "super-light-green": "#C8F2C2",
  red: "#F2495C", "dark-red": "#C4162A", "semi-dark-red": "#E02F44", "light-red": "#FF7383", "super-light-red": "#FFA6B0",
  yellow: "#FADE2A", "dark-yellow": "#E0B400", "semi-dark-yellow": "#F2CC0C", "light-yellow": "#FFEE52", "super-light-yellow": "#FFF899",
  orange: "#FF9830", "dark-orange": "#FA6400", "semi-dark-orange": "#FF780A", "light-orange": "#FFB357", "super-light-orange": "#FFCB7D",
  blue: "#5794F2", "dark-blue": "#1F60C4", "semi-dark-blue": "#3274D9", "light-blue": "#8AB8FF", "super-light-blue": "#C0D8FF",
  purple: "#B877D9", "dark-purple": "#8F3BB8", "semi-dark-purple": "#A352CC", "light-purple": "#CA95E5", "super-light-purple": "#DEB6F2",
  text: "#CCCCDC", transparent: "rgba(0,0,0,0)",
};

// Chart styles: only how the data is drawn (series colors, line widths, the
// area under lines). Background, text, fonts and panel boxes always follow
// Paw's theme. `fill` is the area under lines that have none of their own,
// `lines` scales line widths, `gradient` fades areas downwards. Colors a
// dashboard sets itself (fixed colors, thresholds) are kept.
const THEMES = {
  paw: { label: "Grafana classic", palette: CLASSIC },
  nord: { label: "Nord", palette: ["#88c0d0", "#a3be8c", "#ebcb8b", "#d08770", "#b48ead", "#81a1c1", "#bf616a", "#8fbcbb", "#5e81ac"], fill: 0.12, gradient: true },
  solarized: { label: "Solarized", palette: ["#268bd2", "#859900", "#b58900", "#cb4b16", "#d33682", "#6c71c4", "#2aa198", "#dc322f"], fill: 0.08 },
  neon: { label: "Neon", palette: ["#00f5d4", "#f15bb5", "#fee440", "#00bbf9", "#9b5de5", "#ff7a00", "#7cff6b", "#ff3864"], fill: 0.25, gradient: true, lines: 1.8 },
  pastel: { label: "Pastel", palette: ["#7fb3d5", "#f5b7b1", "#a9dfbf", "#f9e79f", "#d2b4de", "#f8c471", "#76d7c4", "#f1948a"], fill: 0.3, lines: 1.4 },
  ink: { label: "Ink (thin, few colors)", palette: ["#8c8c8c", "#d62728", "#1f77b4", "#ff7f0e", "#2ca02c", "#bcbd22"], lines: 0.8 },
};
let THEME = THEMES.paw;
let PALETTE = CLASSIC;
function applyTheme() { THEME = THEMES[prefs.theme] || THEMES.paw; PALETTE = THEME.palette || CLASSIC; }

const color = (c, fallback = "#73BF69") => (c ? NAMED[c] || c : fallback);
const alpha = (hex, a) => {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  return `rgba(${n >> 16 & 255},${n >> 8 & 255},${n & 255},${a})`;
};

/** The threshold step a value falls in → its color. */
function thresholdColor(v, thresholds, fallback) {
  const steps = thresholds?.steps;
  if (!steps?.length || v == null || typeof v !== "number") return fallback;
  let c = steps[0].color;
  for (const s of steps) if (s.value == null || v >= s.value) c = s.color;
  return color(c, fallback);
}

// ---------- data: Grafana's data frames → series ----------

const REDUCERS = {
  lastNotNull: (v) => { for (let i = v.length - 1; i >= 0; i--) if (v[i] != null && !isNaN(v[i])) return v[i]; return null; },
  last: (v) => (v.length ? v[v.length - 1] : null),
  firstNotNull: (v) => v.find((x) => x != null && !isNaN(x)) ?? null,
  first: (v) => (v.length ? v[0] : null),
  min: (v) => nums(v).reduce((a, b) => Math.min(a, b), Infinity),
  max: (v) => nums(v).reduce((a, b) => Math.max(a, b), -Infinity),
  mean: (v) => { const n = nums(v); return n.length ? n.reduce((a, b) => a + b, 0) / n.length : null; },
  sum: (v) => nums(v).reduce((a, b) => a + b, 0),
  count: (v) => v.length,
  range: (v) => REDUCERS.max(v) - REDUCERS.min(v),
  delta: (v) => { const n = nums(v); return n.length ? n[n.length - 1] - n[0] : null; },
  diff: (v) => REDUCERS.delta(v),
};
REDUCERS.avg = REDUCERS.mean; REDUCERS.current = REDUCERS.lastNotNull; REDUCERS.total = REDUCERS.sum;
function nums(v) { return v.filter((x) => typeof x === "number" && !isNaN(x)); }
function reduce(values, calc) {
  const r = (REDUCERS[calc] || REDUCERS.lastNotNull)(values);
  return r === Infinity || r === -Infinity ? null : r;
}

function labelsText(l) {
  const e = Object.entries(l || {});
  return e.length ? "{" + e.map(([k, v]) => `${k}="${v}"`).join(", ") + "}" : "";
}
const legendName = (fmt, labels) => String(fmt).replace(/\{\{\s*([^}\s]+)\s*\}\}/g, (_, k) => labels?.[k] ?? "");

/** One panel's query results → { series: [{ name, labels, times, values, config }], tables: [{ name, fields }] }. */
function framesToData(results, panel) {
  const series = [], tables = [], logs = [];
  const targets = new Map((panel.targets || []).map((t) => [t.refId, t]));
  for (const [refId, res] of Object.entries(results || {})) {
    if (res.error) throw new GrafanaError(res.error);
    for (const fr of res.frames || []) {
      const fields = (fr.schema?.fields || []).map((f, i) => ({ ...f, values: decodeValues(fr.data, i) }));
      if (!fields.length) continue;
      const name0 = fr.schema?.name || "";
      tables.push({ name: name0 || refId, refId, fields });
      const time = fields.find((f) => f.type === "time");
      const strings = fields.filter((f) => f.type === "string");
      if (time && strings.length && (fr.schema?.meta?.preferredVisualisationType === "logs" || panel.type === "logs")) {
        const line = strings.find((f) => /^(line|body|message|_msg|Line)$/.test(f.name)) || strings[0];
        const labels = fields.find((f) => f.name === "labels");
        time.values.forEach((t, i) => logs.push({ time: t, line: String(line.values[i] ?? ""), labels: labels?.values[i] || null }));
      }
      if (!time) continue;
      for (const f of fields) {
        if (f.type !== "number") continue;
        const t = targets.get(refId);
        const labels = f.labels || {};
        let name = f.config?.displayNameFromDS || f.config?.displayName;
        if (!name && t?.legendFormat && t.legendFormat !== "__auto") name = legendName(t.legendFormat, labels);
        if (!name) {
          const l = Object.keys(labels).length;
          name = l ? (labels.__name__ && l === 1 ? labels.__name__ : labelsText(Object.fromEntries(Object.entries(labels).filter(([k]) => k !== "__name__")))) : (f.name && f.name !== "Value" && f.name !== "value" ? f.name : name0 || f.name || refId);
        }
        series.push({ name, refId, labels, times: time.values, values: f.values, config: f.config || {} });
      }
    }
  }
  logs.sort((a, b) => b.time - a.time);
  return { series, tables, logs };
}
function decodeValues(data, i) {
  const v = data?.values?.[i] || [];
  const ent = data?.entities?.[i];
  if (!ent) return v;
  const out = v.slice();
  for (const k of ["NaN", "Inf", "NegInf"]) for (const j of ent[k] || []) out[j] = k === "NaN" ? NaN : k === "Inf" ? Infinity : -Infinity;
  return out;
}

/** The field config a series gets: the panel's defaults, the frame's, then the overrides that match it. */
function fieldConfig(panel, s) {
  const def = panel.fieldConfig?.defaults || {};
  const cfg = { ...def, ...s.config, custom: { ...(def.custom || {}), ...(s.config?.custom || {}) } };
  for (const o of panel.fieldConfig?.overrides || []) {
    const m = o.matcher || {};
    const hit = (m.id === "byName" && (m.options === s.name || m.options === s.fieldName)) ||
      (m.id === "byRegexp" && safeRe(m.options)?.test(s.name)) ||
      (m.id === "byFrameRefID" && m.options === s.refId);
    if (!hit) continue;
    for (const p of o.properties || []) {
      if (p.id.startsWith("custom.")) cfg.custom[p.id.slice(7)] = p.value;
      else cfg[p.id] = p.value;
    }
  }
  return cfg;
}
function safeRe(s) { try { const m = /^\/(.*)\/([gimsuy]*)$/.exec(s); return m ? new RegExp(m[1], m[2]) : new RegExp(s); } catch { return null; } }

// ---------- variables ----------

function varValues(v) {
  const c = v.current || {};
  const val = c.value ?? (v.type === "query" || v.type === "datasource" ? "" : v.query ?? "");
  return Array.isArray(val) ? val.map(String) : [String(val)];
}

/** $var, ${var}, ${var:fmt}, [[var]] in s, with the dashboard's values. */
function interpolate(s, vars, builtins) {
  if (typeof s !== "string" || !s.includes("$") && !s.includes("[[")) return s;
  return s.replace(/\$\{(\w+)(?::(\w+))?\}|\[\[(\w+)\]\]|\$(\w+)/g, (all, a, fmt, b, c) => {
    const name = a || b || c;
    if (builtins && name in builtins) return builtins[name];
    const v = vars.get(name);
    if (!v) return all;
    let vals = v.values;
    if (vals.length === 1 && (vals[0] === "$__all" || vals[0] === "All")) {
      if (v.def.allValue) return v.def.allValue;
      vals = (v.def.options || []).map((o) => String(o.value)).filter((x) => x !== "$__all");
      if (!vals.length) return ".*";
    }
    if (fmt === "csv") return vals.join(",");
    if (fmt === "pipe") return vals.join("|");
    if (fmt === "raw" || vals.length === 1) return vals.join(",");
    if (fmt === "glob") return `{${vals.join(",")}}`;
    if (fmt === "singlequote") return vals.map((x) => `'${x}'`).join(",");
    if (fmt === "doublequote") return vals.map((x) => `"${x}"`).join(",");
    return `(${vals.map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`;
  });
}
function interpolateDeep(o, vars, builtins) {
  if (typeof o === "string") return interpolate(o, vars, builtins);
  if (Array.isArray(o)) return o.map((x) => interpolateDeep(x, vars, builtins));
  if (o && typeof o === "object") return Object.fromEntries(Object.entries(o).map(([k, v]) => [k, interpolateDeep(v, vars, builtins)]));
  return o;
}

// ---------- drawing helpers ----------

function ellipsis(g, text, w) {
  text = String(text ?? "");
  if (w <= 8) return "";
  if (g.measureText(text).width <= w) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) { const m = (lo + hi + 1) >> 1; g.measureText(text.slice(0, m) + "…").width <= w ? (lo = m) : (hi = m - 1); }
  return text.slice(0, lo) + "…";
}
function roundRect(g, x, y, w, h, r) {
  g.beginPath();
  g.moveTo(x + r, y); g.arcTo(x + w, y, x + w, y + h, r); g.arcTo(x + w, y + h, x, y + h, r);
  g.arcTo(x, y + h, x, y, r); g.arcTo(x, y, x + w, y, r); g.closePath();
}
function niceTicks(min, max, count) {
  if (!(max > min)) { max = min + 1; min -= 1; }
  const raw = (max - min) / Math.max(1, count);
  const p = Math.pow(10, Math.floor(Math.log10(raw)));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * p).find((s) => s >= raw) || raw;
  const out = [];
  for (let v = Math.ceil(min / step) * step; v <= max + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return { ticks: out, lo: Math.floor(min / step) * step, hi: Math.ceil(max / step) * step };
}
const TIME_STEPS = [1e3, 5e3, 1e4, 15e3, 3e4, 6e4, 12e4, 3e5, 6e5, 9e5, 18e5, 36e5, 72e5, 108e5, 216e5, 432e5, 864e5, 1728e5, 6048e5, 2592e6, 31536e6];
function timeTicks(from, to, count) {
  const step = TIME_STEPS.find((s) => (to - from) / s <= count) || TIME_STEPS[TIME_STEPS.length - 1];
  const off = new Date(from).getTimezoneOffset() * 6e4;
  const out = [];
  for (let t = Math.ceil((from - off) / step) * step + off; t <= to; t += step) out.push(t);
  const span = to - from;
  const label = (t) => (span > 864e5 * 2 ? `${pad2(new Date(t).getMonth() + 1)}/${pad2(new Date(t).getDate())}` + (step < 864e5 ? " " + fmtDate(t, false) : "") : step < 6e4 ? fmtDate(t, false, true) : fmtDate(t, false));
  return out.map((t) => ({ t, label: label(t) }));
}

// ---------- the tab ----------

const tabs = new Set();

class GrafanaTab {
  constructor(ctx) {
    this.ctx = ctx;
    this.g = ctx.canvas.getContext("2d");
    this.size(ctx);
    this.theme = ctx.theme || {};
    const st = ctx.state || {};
    this.instance = st.instance || null;
    this.st = { uid: st.uid || null, from: st.from || "now-6h", to: st.to || "now", vars: st.vars || {}, refresh: st.refresh || "", collapsed: st.collapsed || {}, zoom: st.zoom ?? 1 };
    this.scrollX = 0;
    this.dashTime = !st.from; // no range of its own yet: the dashboard's
    this.dash = null;       // the dashboard's JSON
    this.vars = new Map();  // name → { def, values }
    this.panels = [];       // { p, data, error, loading, rect }
    this.list = null;       // the dashboards, when no dashboard is shown
    this.filter = "";
    this.scroll = 0;
    this.hover = null;
    this.drag = null;
    this.error = "";
    this.shown = true;
    this.gen = 0;
    tabs.add(this);
    ctx.on("resize", (s) => { this.size(s); this.draw(); });
    ctx.on("visible", (v) => { this.shown = v; if (v && this.stale) this.reload(); this.timer(); });
    ctx.on("action", ({ id }) => this.act(id));
    // Pointer positions in view coordinates (the tab's, divided by the zoom).
    ctx.on("pointer", (e) => this.pointer({ ...e, x: e.x / (this.zf || 1), y: e.y / (this.zf || 1), ox: e.x, oy: e.y }));
    ctx.on("wheel", (e) => {
      // ⌘/ctrl + wheel (and a pinch, which macOS sends as ctrl + wheel) zooms.
      if ((e.ctrl || e.meta) && this.dash) return this.pinchFrom ? undefined : this.setZoom(this.zoomNow() * Math.exp(-e.dy / 300));
      const z = this.zf || 1, sideways = e.shift && !e.dx ? e.dy : e.dx || 0, down = e.shift && !e.dx ? 0 : e.dy;
      this.scroll = Math.max(0, Math.min(this.maxScroll || 0, this.scroll + down / z));
      this.scrollX = Math.max(0, Math.min(this.maxScrollX || 0, (this.scrollX || 0) + sideways / z));
      this.hover = null; this.draw();
    });
    ctx.on("zoom", ({ dir }) => this.dash && this.setZoom(dir > 0 ? "in" : dir < 0 ? "out" : 1));
    ctx.on("gesture", (e) => {
      if (!this.dash) return;
      if (e.type === "start") this.pinchFrom = this.zoomNow();
      else if (e.type === "change" && this.pinchFrom) this.setZoom(this.pinchFrom * e.scale);
      else this.pinchFrom = null;
    });
    ctx.on("key", (k) => this.key(k));
    ctx.on("open", (w) => w && w.dashboard && this.open(w.dashboard));
    ctx.on("close", () => { tabs.delete(this); clearInterval(this.tick); });
    this.tools();
    prefsReady.then(() => this.start());
  }

  size({ width, height, dpr }) {
    this.w = width; this.h = height; this.dpr = dpr || 1;
    this.ctx.canvas.width = Math.max(1, Math.round(width * this.dpr));
    this.ctx.canvas.height = Math.max(1, Math.round(height * this.dpr));
  }
  // Colors around the charts: always Paw's theme.
  get dark() { return this.theme.dark !== false; }
  get fg() { return this.theme.fg || (this.dark ? "#ccccdc" : "#24292e"); }
  get dim() { return this.theme.dim || "#8e8e99"; }
  get line() { return this.dark ? "rgba(204,204,220,0.12)" : "rgba(36,41,46,0.12)"; }
  get panelBg() { return this.dark ? "rgba(255,255,255,0.035)" : "rgba(0,0,0,0.025)"; }

  save() {
    const { uid, from, to, vars, refresh, collapsed, zoom } = this.st;
    this.ctx.setState({ uid, from, to, vars, refresh, collapsed, zoom, instance: current });
  }

  async start() {
    try {
      await loadConfig();
      if (this.instance) { const n = this.instance; this.instance = null; if (instances[n] && n !== current) { pickCurrent(n); await saveInstances(); } }
      if (!config) { this.error = "Grafana isn't set up.\nRun /grafana setup <url> in a terminal tab: Paw asks for a service account token."; this.chrome(); return this.draw(); }
      if (this.st.uid) await this.load(); else await this.showList();
    } catch (e) { this.fail(e); }
  }
  fail(e) { this.error = String(e && e.message || e); this.loading = false; this.chrome(); this.draw(); }

  // ---------- the list of dashboards ----------

  async showList(query = this.filter) {
    this.st.uid = null; this.dash = null; this.panels = []; this.error = ""; this.scroll = 0; this.filter = query;
    clearInterval(this.tick);
    this.save();
    this.ctx.setTitle("Grafana");
    this.loading = true; this.chrome(); this.draw();
    try { this.list = await search(query); } catch (e) { return this.fail(e); }
    this.loading = false; this.chrome(); this.draw();
  }

  /** A dashboard by uid, link or title; changes: true when Paw Agent asked. */
  async open(what) {
    const r = await resolveDashboard(what);
    this.st = { uid: r.uid, from: r.from || "now-6h", to: r.to || "now", vars: r.vars || {}, refresh: r.refresh || "", collapsed: {}, zoom: this.st.zoom ?? 1 };
    this.dashTime = !r.from;
    this.scroll = 0; this.scrollX = 0;
    await this.load();
    return { dashboard: this.dash?.title, uid: r.uid, link: dashLink(r.uid) };
  }

  // ---------- a dashboard ----------

  async load() {
    const gen = ++this.gen;
    this.error = ""; this.list = null; this.loading = true; this.chrome(); this.draw();
    let d;
    try { d = await api(`/api/dashboards/uid/${encodeURIComponent(this.st.uid)}`); } catch (e) { return this.fail(e.status === 404 ? `No dashboard with uid “${this.st.uid}”` : e); }
    if (gen !== this.gen) return;
    this.dash = d.dashboard;
    this.meta = d.meta || {};
    if (this.dashTime && this.dash.time?.from) { this.st.from = this.dash.time.from; this.st.to = this.dash.time.to || "now"; if (this.dash.refresh) this.st.refresh = this.dash.refresh; }
    this.dashTime = false;
    this.ctx.setTitle(this.dash.title || "Grafana");
    await this.loadVars();
    this.layoutPanels();
    this.save();
    this.timer();
    await this.reload();
  }

  async datasources() {
    if (!this.dsList) {
      try { this.dsList = await api("/api/datasources"); } catch { this.dsList = []; }
      if (!this.dsList.length) {
        try { const fs = await api("/api/frontend/settings"); this.dsList = Object.entries(fs.datasources || {}).map(([name, d]) => ({ name, uid: d.uid, type: d.type, isDefault: d.isDefault })); } catch {}
      }
    }
    return this.dsList;
  }

  async loadVars() {
    this.vars = new Map();
    for (const def of this.dash.templating?.list || []) {
      const chosen = this.st.vars[def.name];
      const v = { def, values: chosen ? [].concat(chosen).map(String) : varValues(def) };
      if (def.type === "custom" && !(def.options || []).length && def.query) def.options = def.query.split(/\s*,\s*/).map((x) => ({ text: x, value: x }));
      if (def.type === "interval" && !(def.options || []).length && def.query) def.options = def.query.split(/\s*,\s*/).map((x) => ({ text: x, value: x }));
      if (def.type === "datasource") {
        const ds = (await this.datasources()).filter((d) => d.type === def.query);
        def.options = ds.map((d) => ({ text: d.name, value: d.uid }));
        if (!chosen && v.values[0] === "default" && ds.length) v.values = [(ds.find((d) => d.isDefault) || ds[0]).uid];
      }
      this.vars.set(def.name, v);
    }
    // Query variables: their values, from Prometheus-like data sources (best effort).
    await Promise.all([...this.vars.values()].filter((v) => v.def.type === "query").map((v) => this.varOptions(v).catch(() => {})));
  }

  async varOptions(v) {
    const def = v.def;
    const q = typeof def.query === "string" ? def.query : def.query?.query || "";
    const m = /^label_values\((?:\s*(.+?)\s*,)?\s*(\w+)\s*\)$/.exec(interpolate(q.trim(), this.vars));
    if (!m) return;
    const ds = await this.dsFor(def.datasource);
    if (!ds?.uid || !/prometheus|loki/.test(ds.type || "")) return;
    const from = Math.floor(parseTime(this.st.from, false) / 1000), to = Math.floor(parseTime(this.st.to, true) / 1000);
    const match = m[1] ? `&match[]=${encodeURIComponent(m[1])}` : "";
    const r = await api(`/api/datasources/uid/${ds.uid}/resources/api/v1/label/${m[2]}/values?start=${from}&end=${to}${match}`);
    const vals = (r.data || []).map(String);
    const re = def.regex ? safeRe(def.regex) : null;
    const opts = (re ? vals.map((x) => { const mm = re.exec(x); return mm ? mm[1] ?? mm[0] : null; }).filter((x) => x != null) : vals);
    def.options = [...(def.includeAll ? [{ text: "All", value: "$__all" }] : []), ...[...new Set(opts)].map((x) => ({ text: x, value: x }))];
    if (!this.st.vars[def.name] && (!v.values[0] || (!def.includeAll && !opts.includes(v.values[0])))) v.values = [def.includeAll ? "$__all" : opts[0] ?? ""];
  }

  async dsFor(ref) {
    let r = ref;
    if (r == null || r === "default" || r === "") {
      const list = await this.datasources();
      const d = list.find((x) => x.isDefault);
      return d ? { uid: d.uid, type: d.type } : null;
    }
    if (typeof r === "string") {
      const s = interpolate(r, this.vars);
      const d = (await this.datasources()).find((x) => x.name === s || x.uid === s);
      return d ? { uid: d.uid, type: d.type } : { uid: s };
    }
    const uid = interpolate(r.uid ?? "", this.vars);
    if (uid) {
      // A variable may hold the datasource's name rather than its uid.
      const list = await this.datasources();
      const d = list.find((x) => x.uid === uid) || list.find((x) => x.name === uid);
      if (d) return { ...r, uid: d.uid, type: d.type };
    }
    return { ...r, uid };
  }

  /** The panels in sections (rows), in the order Grafana lays them out. */
  layoutPanels() {
    const all = (this.dash.panels || []).slice().sort((a, b) => (a.gridPos?.y ?? 0) - (b.gridPos?.y ?? 0) || (a.gridPos?.x ?? 0) - (b.gridPos?.x ?? 0));
    const sections = [{ row: null, panels: [] }];
    for (const p of all) {
      if (p.type === "row") sections.push({ row: p, panels: (p.panels || []).slice() });
      else sections[sections.length - 1].panels.push(p);
    }
    const keep = new Map(this.panels.map((x) => [x.p.id, x]));
    this.sections = sections.map((s) => ({ row: s.row, panels: s.panels.flatMap((p) => expandRepeat(p, this.vars)).map((p) => keep.get(p.id) && keep.get(p.id).p.type === p.type ? Object.assign(keep.get(p.id), { p }) : { p, data: null, error: "", loading: false }) }));
    this.panels = this.sections.flatMap((s) => s.panels);
  }
  collapsed(s) {
    const k = String(s.row?.id ?? "");
    return k in this.st.collapsed ? this.st.collapsed[k] : !!s.row?.collapsed;
  }

  async reload() {
    if (!this.dash) return;
    if (!this.shown) { this.stale = true; return; }
    this.stale = false;
    const gen = ++this.gen;
    let from, to;
    try { from = parseTime(this.st.from, false); to = parseTime(this.st.to, true); } catch (e) { return this.fail(e); }
    this.range = { from, to };
    this.loading = true; this.chrome(); this.draw();
    const visible = this.sections.flatMap((s) => (s.row && this.collapsed(s) ? [] : s.panels));
    const queue = visible.slice();
    const worker = async () => {
      while (queue.length && gen === this.gen) {
        const x = queue.shift();
        x.loading = true;
        try { x.data = await this.query(x.p, from, to); x.error = ""; } catch (e) { x.error = String(e && e.message || e); x.data = null; }
        x.loading = false;
        if (gen === this.gen) this.draw();
      }
    };
    await Promise.all([1, 2, 3, 4, 5, 6].map(worker));
    if (gen !== this.gen) return;
    this.loading = false;
    this.loadedAt = Date.now();
    this.chrome(); this.draw();
  }

  async query(p, from, to) {
    if (["text", "news", "dashlist", "welcome", "gettingstarted", "row"].includes(p.type)) return null;
    const targets = (p.targets || []).filter((t) => !t.hide);
    if (!targets.length) return { series: [], tables: [], logs: [] };
    const width = Math.max(100, Math.round(((p.gridPos?.w || 12) / 24) * this.w));
    const maxDataPoints = p.maxDataPoints || width;
    let intervalMs = Math.max(parseDur(p.interval) || 0, Math.ceil((to - from) / maxDataPoints / 1000) * 1000 || 1000);
    const builtins = { __interval: durText(intervalMs).replace("m", "m"), __interval_ms: String(intervalMs), __range: durText(to - from), __range_s: String(Math.round((to - from) / 1000)), __range_ms: String(to - from), __dashboard: this.dash.title || "" };
    const panelDs = await this.dsFor(p.datasource);
    const queries = [];
    for (const t of targets) {
      const mixed = !panelDs || panelDs.uid === "-- Mixed --" || panelDs.uid === "-- Mixed --".toLowerCase();
      const ds = (mixed || t.datasource) && t.datasource ? await this.dsFor(t.datasource) : panelDs;
      if (ds?.uid === "-- Dashboard --") throw new GrafanaError("This panel shows another panel's data (“-- Dashboard --”), which isn't drawn here yet");
      queries.push({ ...interpolateDeep(t, this.vars, builtins), datasource: ds || undefined, intervalMs, maxDataPoints });
    }
    const r = await api("/api/ds/query", { method: "POST", body: { queries, from: String(from), to: String(to) } }).catch((e) => {
      // A failed query still answers which one and why.
      const res = e.data?.results;
      if (res) { const first = Object.values(res).find((x) => x.error); if (first) throw new GrafanaError(first.error); }
      throw e;
    });
    return framesToData(r.results, p);
  }

  timer() {
    clearInterval(this.tick);
    const ms = parseDur(this.st.refresh);
    if (ms && this.dash && this.shown) this.tick = setInterval(() => { if (!this.loading) this.reload(); }, Math.max(5000, ms));
  }

  setTime(from, to) {
    parseTime(from, false); parseTime(to, true);
    this.st.from = from; this.st.to = to;
    this.save();
    for (const v of this.vars.values()) if (v.def.type === "query") this.varOptions(v).catch(() => {});
    return this.reload();
  }

  // ---------- chrome: actions, status ----------

  chrome() {
    const c = this.ctx;
    if (this.dash) {
      c.setActions([
        { id: "list", label: Object.keys(instances || {}).length > 1 ? current : "Dashboards", icon: ICONS.folder, title: "All dashboards on " + (config ? config.url : "") },
        { id: "range", label: rangeText(this.st.from, this.st.to), icon: ICONS.clock, title: "Time range" },
        { id: "back", label: "‹", title: "Earlier (by the range's length)" },
        { id: "fwd", label: "›", title: "Later", disabled: this.st.to === "now" },
        { id: "zoomout", label: "−", title: "Zoom out (twice the range)" },
        { id: "refresh", label: this.loading ? "Loading…" : "Refresh", disabled: this.loading },
        { id: "auto", label: this.st.refresh ? "⟳ " + this.st.refresh : "⟳ Off", title: "Auto-refresh", on: !!this.st.refresh },
        { id: "zoom-out", label: "", icon: ICONS["zoom-out"], title: "Zoom out (⌘−)" },
        { id: "zoom", label: this.st.zoom === "fit" ? `Fit ${Math.round(this.zoomNow() * 100)} %` : `${Math.round(this.zoomNow() * 100)} %`, title: "Zoom: 100 %, fit to the tab…", on: this.st.zoom === "fit" },
        { id: "zoom-in", label: "", icon: ICONS["zoom-in"], title: "Zoom in (⌘+)" },
        { id: "settings", label: "", icon: ICONS.settings, title: "Layout and chart style" },
      ]);
      const n = this.panels.filter((x) => x.error).length;
      c.setStatus(this.loading ? "Loading…" : n ? `${n} panel${n > 1 ? "s" : ""} failed` : this.loadedAt ? "Updated " + fmtDate(this.loadedAt, false, true) : "");
    } else {
      const pickInst = Object.keys(instances || {}).length > 1 ? [{ id: "instance", label: current, title: "Grafana instance" }] : [];
      c.setActions(config ? [...pickInst, { id: "search", label: this.filter || "Search", icon: ICONS.search, title: "Search dashboards" }, { id: "reload-list", label: "Refresh" }, { id: "settings", label: "", icon: ICONS.settings, title: "Layout and chart style" }] : [{ id: "settings", label: "", icon: ICONS.settings, title: "Layout and chart style" }]);
      c.setStatus(this.loading ? "Loading…" : this.list ? `${this.list.length} dashboards` : "");
    }
    c.setCursor(this.loading && !this.panels.some((x) => x.data) ? "progress" : "default");
  }

  async act(id) {
    try {
      if (id === "list") return this.showList("");
      if (id === "reload-list") return this.showList();
      if (id === "instance") {
        const pick = await paw.ui.menu(instanceList().map((i) => ({ id: i.name, label: i.name, sub: i.url.replace(/^https?:\/\//, ""), check: i.current })), { x: 10, y: 0 });
        if (pick) await useInstance(pick);
        return;
      }
      if (id === "search") {
        const q = await paw.ui.input({ x: Math.max(10, this.w - 330), y: 8, width: 300, height: 24, value: this.filter, select: [0, this.filter.length] });
        if (q != null) return this.showList(q);
        return;
      }
      if (id === "refresh") return this.reload();
      if (id === "zoom-in") return this.setZoom("in");
      if (id === "zoom-out") return this.setZoom("out");
      if (id === "zoom") {
        const cur = this.st.zoom;
        const pick = await paw.ui.menu([
          { id: "fit", label: "Fit to the tab", sub: "the whole dashboard, at most 100 %", check: cur === "fit" },
          { id: "1", label: "Actual size (100 %)", sub: "⌘0", check: cur === 1 },
          "-",
          ...ZOOMS.filter((z) => z !== 1).map((z) => ({ id: String(z), label: `${Math.round(z * 100)} %`, check: cur === z })),
        ], { x: this.w - 200, y: 0 });
        if (pick) this.setZoom(pick === "fit" ? "fit" : Number(pick));
        return;
      }
      if (id === "settings") return this.settingsMenu();
      if (id === "range") {
        const pick = await paw.ui.menu([...RANGES.map((r) => ({ id: r[0] + "|" + (r[2] || "now"), label: r[1], check: this.st.from === r[0] && this.st.to === (r[2] || "now") })), "-", { id: "custom", label: "Custom…" }], { x: this.w - 260, y: 0 });
        if (pick === "custom") {
          const v = `${this.st.from} to ${this.st.to}`;
          const t = await paw.ui.input({ x: Math.max(10, this.w - 330), y: 8, width: 320, height: 24, value: v, select: [0, v.length] });
          if (t == null) return;
          const [f, to] = t.split(/\s+to\s+/);
          return this.setTime(f.trim(), (to || "now").trim());
        }
        if (pick) { const [f, t] = pick.split("|"); return this.setTime(f, t); }
        return;
      }
      if (id === "auto") {
        const pick = await paw.ui.menu(REFRESHES.map((r) => ({ id: r || "off", label: r || "Off", check: this.st.refresh === r })), { x: this.w - 140, y: 0 });
        if (pick) { this.st.refresh = pick === "off" ? "" : pick; this.save(); this.timer(); this.chrome(); }
        return;
      }
      if (id === "back" || id === "fwd" || id === "zoomout") {
        const { from, to } = this.range || { from: parseTime(this.st.from), to: parseTime(this.st.to, true) };
        const span = to - from;
        if (id === "zoomout") return this.setTime(String(Math.round(from - span / 2)), this.st.to === "now" ? "now" : String(Math.round(Math.min(Date.now(), to + span / 2))));
        const d = id === "back" ? -span / 2 : span / 2;
        const nt = Math.min(Date.now(), to + d);
        return this.setTime(String(Math.round(nt - span)), nt >= Date.now() - 1000 ? "now" : String(Math.round(nt)));
      }
    } catch (e) { this.ctx.setStatus(String(e.message || e)); }
  }

  key(k) {
    if (k.key === "r" && !k.mod) return this.reload();
    if (k.key === "Escape" && this.dash) return this.showList("");
    const vh = this.vh || this.h;
    if (k.key === "ArrowDown" || k.key === "PageDown") { this.scroll = Math.min(this.maxScroll || 0, this.scroll + (k.key === "PageDown" ? vh - 60 : 40)); this.draw(); }
    if (k.key === "ArrowUp" || k.key === "PageUp") { this.scroll = Math.max(0, this.scroll - (k.key === "PageUp" ? vh - 60 : 40)); this.draw(); }
    if (k.key === "ArrowRight") { this.scrollX = Math.min(this.maxScrollX || 0, (this.scrollX || 0) + 60); this.draw(); }
    if (k.key === "ArrowLeft") { this.scrollX = Math.max(0, (this.scrollX || 0) - 60); this.draw(); }
  }

  // ---------- pointer ----------

  hit(x, y) {
    for (const z of this.zones || []) if (x >= z.x && x <= z.x + z.w && y >= z.y && y <= z.y + z.h) return z;
    return null;
  }

  async pointer(e) {
    const z = this.hit(e.x, e.y);
    if (e.type === "pointermove" || e.type === "pointerleave") {
      if (this.drag) { this.drag.x1 = e.x; this.draw(); return; }
      const h = e.type === "pointerleave" ? null : z && z.kind === "plot" ? { z, x: e.x, y: e.y } : z ? { z } : null;
      const was = this.hover;
      this.hover = h;
      this.ctx.setCursor(z && (z.kind === "plot" ? "crosshair" : z.kind === "row" || z.kind === "dash" || z.kind === "var" ? "pointer" : "default") || "default");
      if (h?.z.kind === "plot" || was?.z.kind === "plot" || (h?.z !== was?.z)) this.draw();
      return;
    }
    if (e.type === "pointerdown" && z?.kind === "plot" && e.button === 0) { this.drag = { z, x0: e.x, x1: e.x }; return; }
    if (e.type === "pointerup" && this.drag) {
      const d = this.drag; this.drag = null;
      if (Math.abs(d.x1 - d.x0) > 6) {
        const t = (x) => d.z.from + ((Math.max(d.z.x, Math.min(d.z.x + d.z.w, x)) - d.z.x) / d.z.w) * (d.z.to - d.z.from);
        const a = t(Math.min(d.x0, d.x1)), b = t(Math.max(d.x0, d.x1));
        return this.setTime(String(Math.round(a)), String(Math.round(b)));
      }
      this.draw();
      return;
    }
    if (e.type === "dblclick" && z?.kind === "plot") return this.act("zoomout");
    if (e.type !== "pointerup") return;
    if (z?.kind === "dash") return this.open(z.uid).catch((err) => this.fail(err));
    if (z?.kind === "row") {
      const k = String(z.s.row.id);
      this.st.collapsed[k] = !this.collapsed(z.s);
      this.save();
      if (!this.st.collapsed[k]) this.reload(); else this.draw();
      return;
    }
    if (z?.kind === "var") return this.pickVar(z.v, e.ox, e.oy);
  }

  /** ⚙: the plugin's settings, for every Grafana tab. */
  async settingsMenu() {
    const L = prefs.layout;
    const pick = await paw.ui.menu([
      { id: "h-layout", label: "When charts get too narrow", disabled: true },
      { id: "layout:wrap", label: "Wrap them onto new lines", check: L === "wrap" },
      { id: "layout:scroll", label: "Keep the grid, scroll sideways", check: L === "scroll" },
      { id: "layout:grid", label: "Squeeze them into the tab", check: L === "grid" },
      { id: "minwidth", label: `Narrowest chart: ${prefs.minWidth} px…` },
      { id: "aspect", label: "Keep charts' proportions (heights follow widths)", check: prefs.aspect !== false },
      "-",
      { id: "h-theme", label: "Chart style", disabled: true },
      ...Object.entries(THEMES).map(([k, t]) => ({ id: "theme:" + k, label: t.label, check: prefs.theme === k })),
    ], { x: this.w - 260, y: 0 });
    if (!pick) return;
    if (pick === "minwidth") {
      const v = String(prefs.minWidth);
      const t = await paw.ui.input({ x: Math.max(10, this.w - 200), y: 8, width: 120, height: 24, value: v, select: [0, v.length] });
      const n = Math.round(Number(t));
      if (t != null && n >= 120 && n <= 2000) await setPrefs({ minWidth: n });
      else if (t != null) this.ctx.setStatus("The narrowest chart: 120 to 2000 px");
    } else if (pick === "aspect") {
      await setPrefs({ aspect: prefs.aspect === false });
    } else {
      const [k, v] = pick.split(":");
      await setPrefs({ [k]: v });
    }
    for (const t of tabs) t.chrome();
  }

  async pickVar(v, x, y) {
    const def = v.def;
    if (def.type === "textbox" || def.type === "constant" || !(def.options || []).length) {
      if (def.type === "constant") return;
      const val = v.values.join(",");
      const t = await paw.ui.input({ x, y, width: 200, height: 24, value: val, select: [0, val.length] });
      if (t == null) return;
      v.values = [t];
    } else {
      const pick = await paw.ui.menu(def.options.slice(0, 200).map((o) => ({ id: String(o.value), label: String(o.text ?? o.value), check: v.values.includes(String(o.value)) })), { x, y: y + 6 });
      if (pick == null) return;
      if (def.multi && pick !== "$__all") {
        const cur = v.values.filter((x) => x !== "$__all");
        v.values = cur.includes(pick) ? cur.filter((x) => x !== pick) : [...cur, pick];
        if (!v.values.length) v.values = [pick];
      } else v.values = [pick];
    }
    this.st.vars[def.name] = v.values.length === 1 ? v.values[0] : v.values;
    this.save();
    for (const w of this.vars.values()) if (w !== v && w.def.type === "query") await this.varOptions(w).catch(() => {});
    this.layoutPanels();
    this.reload();
  }

  // ---------- drawing ----------

  clear() {
    const g = this.g;
    g.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    g.clearRect(0, 0, this.w, this.h);
    this.zones = [];
    return g;
  }

  draw() {
    if (this.raf) return;
    this.raf = setTimeout(() => { this.raf = null; this.paint(); }, 0);
  }

  /** The zoom shown: a number, or the one "fit" works out (never above 100 %). */
  zoomNow() {
    if (this.st.zoom !== "fit") return Number(this.st.zoom) || 1;
    if (!this.sections || !this.dash) return 1;
    const key = `${this.w}x${this.h}:${this.layoutKey()}`;
    if (this.fitFor?.key === key) return this.fitFor.z;
    const fits = (z) => this.layout(this.g, this.w / z).h * z <= this.h;
    let lo = 0.2, hi = 1;
    if (fits(1)) lo = 1;
    else for (let i = 0; i < 12; i++) { const m = (lo + hi) / 2; if (fits(m)) lo = m; else hi = m; }
    this.fitFor = { key, z: lo };
    return lo;
  }
  layoutKey() {
    return [prefs.layout, prefs.minWidth, prefs.aspect, this.panels.length, JSON.stringify(this.st.collapsed), [...this.vars.values()].map((v) => v.values.join()).join("|")].join(";");
  }

  setZoom(z) {
    if (z === "in" || z === "out") {
      const cur = this.zoomNow();
      const next = z === "in" ? ZOOMS.find((x) => x > cur + 0.001) : [...ZOOMS].reverse().find((x) => x < cur - 0.001);
      z = next ?? cur;
    }
    this.st.zoom = z === "fit" ? "fit" : Math.max(0.2, Math.min(3, Number(z) || 1));
    this.save(); this.chrome(); this.draw();
  }

  /** Where everything goes on a page `W` wide (content pixels, before zoom and
   *  scrolling): the variables' chips, the rows, the panels' rects. → { w, h } */
  layout(g, W) {
    const out = { chips: [], rows: [] };
    let top = PAD, contentW = W;
    const shownVars = [...this.vars.values()].filter((v) => v.def.hide !== 2);
    if (shownVars.length) {
      let x = PAD;
      g.font = `400 12px ${FONT}`;
      for (const v of shownVars) {
        const label = v.def.hide === 1 ? "" : (v.def.label || v.def.name);
        const val = v.values.map((x) => (x === "$__all" ? "All" : ((v.def.options || []).find((o) => String(o.value) === x)?.text ?? x))).join(" + ") || "—";
        const lw = label ? g.measureText(label).width + 16 : 0;
        const vw = Math.min(220, g.measureText(val).width + 26);
        if (x + lw + vw > W - PAD && x > PAD) { x = PAD; top += 28; }
        out.chips.push({ v, label, val, x, y: top, lw, vw });
        x += lw + vw + 8;
      }
      top += BAR;
    }
    const gpOf = (x) => x.p.gridPos || { x: 0, y: 0, w: 12, h: 8 };
    const minW = Math.max(120, Number(prefs.minWidth) || 300);
    // "scroll": the whole dashboard as wide as its narrowest panel needs.
    let needW = 0;
    if (prefs.layout === "scroll") {
      const narrow = Math.min(24, ...this.sections.flatMap((s) => s.panels.map((x) => gpOf(x).w || 24)));
      needW = Math.ceil(((minW + GAP) * 24) / narrow - GAP + PAD * 2);
      contentW = Math.max(W, needW);
    }
    const unit = (contentW - PAD * 2 + GAP) / 24;
    const refUnit = (REF_W - PAD * 2 + GAP) / 24;
    // Height per grid row: scaled with the width so panels keep their shape.
    // Scaled with the tab's width at 100 % (not the zoomed view's), so zoom
    // scales the whole page alike and "fit" can fit.
    const unit100 = (Math.max(this.w || W, needW) - PAD * 2 + GAP) / 24;
    const pitch = prefs.aspect === false ? CELL + GAP : (CELL + GAP) * (unit100 / refUnit);
    for (const s of this.sections) {
      if (s.row) {
        out.rows.push({ s, y: top });
        top += CELL + GAP;
        if (this.collapsed(s)) continue;
      }
      if (!s.panels.length) continue;
      const y0 = Math.min(...s.panels.map((x) => gpOf(x).y ?? 0));
      let bottom = top;
      const squeezed = s.panels.some((x) => gpOf(x).w * unit - GAP < minW);
      if (prefs.layout !== "wrap" || !squeezed) {
        // The dashboard's own grid.
        for (const x of s.panels) {
          const gp = gpOf(x);
          x.rect = { x: PAD + gp.x * unit, y: top + (gp.y - y0) * pitch, w: gp.w * unit - GAP, h: Math.max(40, gp.h * pitch - GAP) };
          bottom = Math.max(bottom, x.rect.y + x.rect.h + GAP);
        }
      } else {
        // Wrapped: as many equal columns as fit, each grid row on new lines.
        const avail = contentW - PAD * 2;
        const cols = Math.max(1, Math.floor((avail + GAP) / (minW + GAP)));
        const cw = (avail - (cols - 1) * GAP) / cols;
        const order = s.panels.slice().sort((a, b) => gpOf(a).y - gpOf(b).y || gpOf(a).x - gpOf(b).x);
        let y = top, col = 0, lineH = 0, lastY = null;
        for (const x of order) {
          const gp = gpOf(x);
          if (col > 0 && (col >= cols || gp.y !== lastY)) { y += lineH + GAP; col = 0; lineH = 0; }
          const h = prefs.aspect === false ? gp.h * (CELL + GAP) - GAP
            : Math.max(40, (gp.h * (CELL + GAP) - GAP) * (cw / Math.max(1, gp.w * refUnit - GAP)));
          x.rect = { x: PAD + col * (cw + GAP), y, w: cw, h };
          lineH = Math.max(lineH, h); col++; lastY = gp.y;
        }
        bottom = y + lineH + GAP;
      }
      top = bottom;
    }
    out.w = contentW; out.h = top + PAD;
    return out;
  }

  paint() {
    const g = this.clear();
    this.zf = 1; this.vw = this.w; this.vh = this.h;
    if (this.error) return this.message(this.error, true);
    if (!this.dash) return this.list ? this.paintList(g) : this.message(this.loading ? "Loading…" : "");
    const z = this.zoomNow();
    const vw = this.w / z, vh = this.h / z;   // the view, in content pixels
    this.zf = z; this.vw = vw; this.vh = vh;
    const L = this.layout(g, vw);
    this.maxScroll = Math.max(0, L.h - vh);
    this.maxScrollX = Math.max(0, L.w - vw);
    this.scroll = Math.min(this.scroll, this.maxScroll);
    this.scrollX = Math.min(this.scrollX || 0, this.maxScrollX);
    const sx = this.scrollX, sy = this.scroll;
    g.setTransform(this.dpr * z, 0, 0, this.dpr * z, 0, 0);
    // From here on, view coordinates (content minus scrolling); zones too.
    g.font = `400 12px ${FONT}`;
    for (const c of L.chips) {
      const x = c.x - sx, y = c.y - sy;
      roundRect(g, x, y, c.lw + c.vw, 24, 4);
      g.strokeStyle = this.line; g.stroke();
      if (c.label) { g.fillStyle = this.panelBg; g.fillRect(x + 1, y + 1, c.lw - 1, 22); g.fillStyle = this.dim; g.fillText(c.label, x + 8, y + 16); }
      g.fillStyle = this.fg; g.fillText(ellipsis(g, c.val, c.vw - 24), x + c.lw + 8, y + 16);
      g.fillStyle = this.dim; g.fillText("▾", x + c.lw + c.vw - 14, y + 16);
      this.zones.push({ kind: "var", v: c.v, x: x + c.lw, y, w: c.vw, h: 24 });
    }
    for (const { s, y: ry } of L.rows) {
      const y = ry - sy, col = this.collapsed(s);
      if (y > vh || y + CELL < 0) continue;
      g.font = `600 14px ${FONT}`; g.fillStyle = this.fg;
      g.fillText(`${col ? "▸" : "▾"} ${interpolate(s.row.title || "Row", this.vars)}`, PAD - sx, y + 20);
      if (col) { g.font = `400 12px ${FONT}`; g.fillStyle = this.dim; const tw = g.measureText(`▸ ${s.row.title || "Row"}`).width; g.fillText(`(${s.panels.length} panel${s.panels.length === 1 ? "" : "s"})`, PAD - sx + tw + 26, y + 20); }
      this.zones.push({ kind: "row", s, x: 0, y, w: vw, h: CELL });
    }
    for (const s of this.sections) {
      if (s.row && this.collapsed(s)) continue;
      for (const x of s.panels) {
        if (!x.rect) continue;
        const r = { ...x.rect, x: x.rect.x - sx, y: x.rect.y - sy };
        if (r.y > vh || r.y + r.h < 0 || r.x > vw || r.x + r.w < 0) continue;
        this.paintPanel(g, x, r);
      }
    }
    // Scroll bars, at the tab's edges.
    g.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    g.fillStyle = this.dark ? "rgba(255,255,255,0.18)" : "rgba(0,0,0,0.18)";
    if (this.maxScroll > 0) {
      const th = Math.max(30, (this.h * vh) / L.h);
      roundRect(g, this.w - 6, (sy / this.maxScroll) * (this.h - th), 4, th, 2); g.fill();
    }
    if (this.maxScrollX > 0) {
      const tw = Math.max(30, (this.w * vw) / L.w);
      roundRect(g, (sx / this.maxScrollX) * (this.w - tw), this.h - 6, tw, 4, 2); g.fill();
    }
  }

  message(text, isError) {
    const g = this.g;
    const lines = String(text || "").split("\n");
    lines.forEach((l, i) => {
      g.font = `${i === 0 && isError ? 600 : 400} ${i === 0 ? 14 : 12.5}px ${FONT}`;
      g.fillStyle = i === 0 && isError ? "#F2495C" : this.dim;
      g.textAlign = "center";
      g.fillText(ellipsis(g, l, this.w - 40), this.w / 2, this.h / 2 - (lines.length - 1) * 10 + i * 22);
    });
    g.textAlign = "left";
  }

  paintList(g) {
    if (!this.list.length) return this.message(this.filter ? `No dashboards match “${this.filter}”` : "No dashboards.");
    let y = PAD + 4 - this.scroll;
    g.font = `600 15px ${FONT}`; g.fillStyle = this.fg;
    g.fillText(this.filter ? `Dashboards matching “${this.filter}”` : `Dashboards on ${config.url.replace(/^https?:\/\//, "")}`, PAD + 6, y + 16);
    y += 34;
    let folder = null;
    for (const d of this.list) {
      if (d.folder !== folder) {
        folder = d.folder;
        g.font = `600 11.5px ${FONT}`; g.fillStyle = this.dim;
        drawFolder(g, PAD + 6, y + 8, 13, this.dim);
        g.fillText(folder, PAD + 26, y + 18);
        y += 26;
      }
      const hov = this.hover?.z?.uid === d.uid;
      if (hov) { g.fillStyle = this.dark ? "rgba(255,255,255,0.06)" : "rgba(0,0,0,0.05)"; roundRect(g, PAD, y, this.w - PAD * 2, 30, 5); g.fill(); }
      g.font = `400 13px ${FONT}`; g.fillStyle = this.fg;
      g.fillText(ellipsis(g, d.title, this.w * 0.6), PAD + 22, y + 20);
      if (d.tags.length) {
        g.font = `400 11px ${FONT}`;
        let x = this.w - PAD - 8;
        for (const t of d.tags.slice(0, 4).reverse()) {
          const tw = g.measureText(t).width + 12;
          x -= tw;
          g.fillStyle = alpha(PALETTE[[...t].reduce((a, c) => a + c.charCodeAt(0), 0) % PALETTE.length], 0.25);
          roundRect(g, x, y + 7, tw, 17, 3); g.fill();
          g.fillStyle = this.fg; g.fillText(t, x + 6, y + 19);
          x -= 4;
        }
      }
      this.zones.push({ kind: "dash", uid: d.uid, x: PAD, y, w: this.w - PAD * 2, h: 30 });
      y += 32;
    }
    this.maxScroll = Math.max(0, y + this.scroll + PAD - this.h);
  }

  paintPanel(g, x, r) {
    const p = x.p;
    g.save();
    roundRect(g, r.x, r.y, r.w, r.h, 4);
    if (!p.transparent) { g.fillStyle = this.panelBg; g.fill(); g.strokeStyle = this.line; g.lineWidth = 1; g.stroke(); }
    g.clip();
    const title = interpolate(p.title || "", this.vars);
    g.font = `500 13px ${FONT}`; g.fillStyle = this.fg; g.textAlign = "left";
    if (title) g.fillText(ellipsis(g, title, r.w - 40), r.x + 8, r.y + 20);
    if (x.loading) { g.fillStyle = this.dim; g.fillText("⟳", r.x + r.w - 20, r.y + 20); }
    if (x.error) { g.fillStyle = "#F2495C"; g.font = `700 13px ${FONT}`; g.fillText("!", r.x + r.w - 16, r.y + 20); }
    const body = { x: r.x + 8, y: r.y + (title ? 30 : 8), w: r.w - 16, h: r.h - (title ? 38 : 16) };
    try {
      if (x.error && !x.data) this.note(g, body, x.error, "#F2495C");
      else if (p.type === "text") this.paintText(g, body, p);
      else if (!x.data) this.note(g, body, x.loading ? "" : "No data");
      else {
        const f = PAINTERS[p.type === "graph" ? "timeseries" : p.type === "singlestat" ? "stat" : p.type];
        if (!f) this.note(g, body, `“${p.type}” panels aren't drawn here yet`);
        else f.call(this, g, body, p, x.data, x);
      }
    } catch (e) { this.note(g, body, String(e.message || e), "#F2495C"); }
    g.restore();
  }

  note(g, b, text, c) {
    g.font = `400 12px ${FONT}`; g.fillStyle = c || this.dim; g.textAlign = "center";
    const words = String(text).split(/\s+/); const lines = []; let cur = "";
    for (const w of words) { const t = cur ? cur + " " + w : w; if (g.measureText(t).width > b.w - 16 && cur) { lines.push(cur); cur = w; } else cur = t; }
    if (cur) lines.push(cur);
    const shown = lines.slice(0, Math.max(1, Math.floor(b.h / 16)));
    shown.forEach((l, i) => g.fillText(ellipsis(g, l, b.w - 8), b.x + b.w / 2, b.y + b.h / 2 - (shown.length - 1) * 8 + i * 16 + 4));
    g.textAlign = "left";
  }

  paintText(g, b, p) {
    const src = String(p.options?.content ?? p.content ?? "");
    const text = interpolate(src, this.vars).replace(/<[^>]+>/g, "").replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/[*_`]/g, "");
    let y = b.y + 14;
    for (const raw of text.split("\n")) {
      const h = /^(#{1,6})\s+(.*)/.exec(raw);
      g.font = h ? `600 ${18 - h[1].length}px ${FONT}` : `400 12.5px ${FONT}`;
      g.fillStyle = this.fg;
      const words = (h ? h[2] : raw).split(" ");
      let cur = "";
      for (const w of words) {
        const t = cur ? cur + " " + w : w;
        if (g.measureText(t).width > b.w && cur) { g.fillText(cur, b.x, y); y += 17; cur = w; } else cur = t;
      }
      g.fillText(cur, b.x, y); y += h ? 22 : 17;
      if (y > b.y + b.h) break;
    }
  }

  // ---------- Paw Agent's tools ----------

  async switchTo(instance) {
    const n = instanceFor(instance);
    if (!n) throw new Error(`No Grafana instance “${instance}”: ${instanceList().map((i) => i.name).join(", ")}`);
    await useInstance(n);
  }

  tools() {
    const c = this.ctx;
    c.tool("shown", () => {
      if (!config) return { note: "Grafana isn't set up: the user runs /grafana setup <url> in a terminal tab." };
      const others = instanceList().length > 1 ? { instances: instanceList() } : {};
      if (!this.dash) return { instance: config.name, url: config.url, ...others, dashboards: (this.list || []).slice(0, 100).map((d) => ({ uid: d.uid, title: d.title, folder: d.folder })), note: this.error || "No dashboard is open: grafana__open shows one." };
      return {
        instance: config.name, ...others,
        dashboard: this.dash.title, uid: this.st.uid, link: dashLink(this.st.uid),
        time: { from: this.st.from, to: this.st.to, shown: rangeText(this.st.from, this.st.to), fromISO: this.range && new Date(this.range.from).toISOString(), toISO: this.range && new Date(this.range.to).toISOString() },
        refresh: this.st.refresh || "off",
        variables: Object.fromEntries([...this.vars.values()].map((v) => [v.def.name, v.values.length === 1 ? v.values[0] : v.values])),
        loading: !!this.loading,
        panels: this.sections.flatMap((s) => s.panels.map((x) => ({ id: x.p.id, title: interpolate(x.p.title || "", this.vars), type: x.p.type, row: s.row ? s.row.title : undefined, collapsed: s.row && this.collapsed(s) ? true : undefined, ...summary(x) }))),
      };
    });
    c.tool("panel_data", ({ panel, points }) => {
      const x = this.findPanel(panel);
      const n = Math.max(2, Math.min(500, Number(points) || 60));
      if (x.error) return { panel: x.p.title, error: x.error };
      if (!x.data) return { panel: x.p.title, note: x.loading ? "Still loading" : "No data (a collapsed row's panels load when it's opened)" };
      const cfg = x.p.fieldConfig?.defaults || {};
      if (x.data.series.length && !["table", "logs"].includes(x.p.type)) {
        return { panel: x.p.title, type: x.p.type, unit: cfg.unit || "short", series: x.data.series.slice(0, 50).map((s) => {
          const step = Math.max(1, s.values.length / n);
          const pts = [];
          for (let i = 0; i < s.values.length && pts.length < n; i += step) { const j = Math.floor(i); pts.push([new Date(s.times[j]).toISOString(), s.values[j]]); }
          if (s.values.length && pts.length && pts[pts.length - 1][0] !== new Date(s.times[s.times.length - 1]).toISOString()) pts[pts.length - 1] = [new Date(s.times[s.times.length - 1]).toISOString(), s.values[s.values.length - 1]];
          return { name: s.name, labels: s.labels, points: pts };
        }) };
      }
      if (x.data.logs.length) return { panel: x.p.title, type: x.p.type, lines: x.data.logs.slice(0, n).map((l) => ({ time: new Date(l.time).toISOString(), line: l.line.slice(0, 500) })) };
      return { panel: x.p.title, type: x.p.type, tables: x.data.tables.slice(0, 5).map((t) => ({ name: t.name, columns: t.fields.map((f) => f.name), rows: rowsOf(t).slice(0, n) })) };
    });
    c.tool("search", async ({ query, instance }) => {
      await loadConfig();
      if (instance) await this.switchTo(instance);
      const hits = await search(query || "");
      return { instance: config.name, url: config.url, dashboards: hits.map((d) => ({ uid: d.uid, title: d.title, folder: d.folder, tags: d.tags, link: d.url })) };
    });
    c.tool("open", async ({ dashboard, instance }) => {
      await loadConfig();
      if (instance) await this.switchTo(instance);
      else { const i = instanceFor(dashboard); if (i) await useInstance(i); }
      try { return await this.open(dashboard); } catch (e) {
        if (e.hits) return { error: e.message, candidates: e.hits.slice(0, 20).map((d) => ({ uid: d.uid, title: d.title, folder: d.folder })) };
        throw e;
      }
    });
    c.tool("set_time", async ({ from, to }) => {
      if (!this.dash) throw new Error("No dashboard is open");
      await this.setTime(String(from), String(to || "now"));
      return { from: this.st.from, to: this.st.to, shown: rangeText(this.st.from, this.st.to) };
    });
  }

  findPanel(q) {
    const s = String(q ?? "").trim().toLowerCase();
    const x = this.panels.find((x) => String(x.p.id) === s) || this.panels.find((x) => interpolate(x.p.title || "", this.vars).toLowerCase() === s) || this.panels.find((x) => (x.p.title || "").toLowerCase().includes(s));
    if (!x) throw new Error(`No panel “${q}” on this dashboard (grafana__shown lists them)`);
    return x;
  }
}

function rowsOf(t) {
  const n = Math.max(0, ...t.fields.map((f) => f.values.length));
  const rows = [];
  for (let i = 0; i < n; i++) rows.push(t.fields.map((f) => (f.type === "time" && f.values[i] != null ? new Date(f.values[i]).toISOString() : f.values[i])));
  return rows;
}

function summary(x) {
  if (x.error) return { error: x.error };
  if (!x.data) return x.loading ? { loading: true } : {};
  const d = x.data;
  if (x.p.type === "logs" || (d.logs.length && !d.series.length)) return { lines: d.logs.length, latest: d.logs.slice(0, 3).map((l) => l.line.slice(0, 200)) };
  if (x.p.type === "table" || !d.series.length) return { tables: d.tables.slice(0, 3).map((t) => ({ columns: t.fields.map((f) => f.name), rows: rowsOf(t).length, first: rowsOf(t).slice(0, 5) })) };
  const cfg = x.p.fieldConfig?.defaults || {};
  return { series: d.series.slice(0, 20).map((s) => {
    const c = fieldConfig(x.p, s), f = (v) => formatValue(v, c.unit || cfg.unit, c.decimals);
    return { name: s.name, last: f(reduce(s.values, "lastNotNull")), min: f(reduce(s.values, "min")), max: f(reduce(s.values, "max")), mean: f(reduce(s.values, "mean")) };
  }), more: d.series.length > 20 ? d.series.length - 20 : undefined };
}

/** A panel repeated for each value of a variable (repeat: "var"). */
function expandRepeat(p, vars) {
  if (!p.repeat || !vars.has(p.repeat)) return [p];
  const v = vars.get(p.repeat);
  let vals = v.values;
  if (vals.includes("$__all")) vals = (v.def.options || []).map((o) => String(o.value)).filter((x) => x !== "$__all");
  if (vals.length <= 1) return [p];
  const gp = p.gridPos || { x: 0, y: 0, w: 12, h: 8 };
  const horiz = p.repeatDirection !== "v";
  const per = horiz ? Math.max(1, Math.floor(24 / (p.maxPerRow ? 24 / p.maxPerRow : gp.w))) : 1;
  const w = horiz ? Math.floor(24 / Math.min(per, vals.length)) : gp.w;
  return vals.map((val, i) => {
    const one = new Map(vars);
    one.set(p.repeat, { def: v.def, values: [val] });
    return { ...p, id: i ? `${p.id}-${i}` : p.id, title: interpolate(p.title || "", one), targets: interpolateDeep(p.targets || [], one),
      gridPos: horiz ? { x: (i % per) * w, y: gp.y + Math.floor(i / per) * gp.h, w, h: gp.h } : { x: gp.x, y: gp.y + i * gp.h, w: gp.w, h: gp.h } };
  });
}

// ---------- the panels ----------

function seriesColor(p, s, i, cfg) {
  const c = cfg.color || {};
  if (c.mode === "fixed" && c.fixedColor) return color(c.fixedColor);
  if (c.mode === "thresholds") return thresholdColor(reduce(s.values, "lastNotNull"), cfg.thresholds, PALETTE[i % PALETTE.length]);
  if (c.mode === "shades" && c.fixedColor) return color(c.fixedColor);
  return PALETTE[i % PALETTE.length];
}

function legendOn(p) {
  const l = p.options?.legend;
  if (p.type === "graph") return p.legend?.show !== false;
  return !l || (l.showLegend !== false && l.displayMode !== "hidden");
}

const PAINTERS = {
  timeseries(g, b, p, data) {
    const ss = data.series.filter((s) => !fieldConfig(p, s).custom?.hideFrom?.viz);
    if (!ss.length) return this.note(g, b, "No data");
    const { from, to } = this.range;
    const cfgs = ss.map((s) => fieldConfig(p, s));
    const unit = cfgs[0].unit, decimals = cfgs[0].decimals;
    const stack = cfgs[0].custom?.stacking?.mode === "normal" || (p.type === "graph" && p.stack);
    // Legend: names in rows under the chart.
    let legendH = 0, items = [];
    if (legendOn(p)) {
      g.font = `400 11.5px ${FONT}`;
      let lx = 0, rows = 1;
      items = ss.map((s, i) => { const w = Math.min(b.w, g.measureText(s.name).width + 22); if (lx + w > b.w && lx > 0) { rows++; lx = 0; } const it = { s, i, x: lx, row: rows - 1, w }; lx += w + 10; return it; });
      legendH = Math.min(rows, Math.max(1, Math.floor(b.h / 4 / 16))) * 16 + 4;
    }
    // Values (stacked: added up by index).
    const vals = ss.map((s) => s.values.map((v) => (typeof v === "number" && isFinite(v) ? v : null)));
    if (stack) for (let i = 1; i < vals.length; i++) if (vals[i].length === vals[i - 1].length) vals[i] = vals[i].map((v, j) => (v == null ? null : v + (vals[i - 1][j] ?? 0)));
    let lo = Infinity, hi = -Infinity;
    for (const v of vals) for (const x of v) if (x != null) { if (x < lo) lo = x; if (x > hi) hi = x; }
    const c0 = cfgs[0];
    if (c0.min != null) lo = c0.min; else if (lo > 0 && (c0.custom?.drawStyle === "bars" || hi / Math.max(lo, 1e-9) > 1.5 || stack)) lo = 0;
    if (c0.max != null) hi = c0.max;
    if (c0.custom?.axisSoftMin != null) lo = Math.min(lo, c0.custom.axisSoftMin);
    if (c0.custom?.axisSoftMax != null) hi = Math.max(hi, c0.custom.axisSoftMax);
    if (!isFinite(lo)) { lo = 0; hi = 1; }
    const plotH = b.h - legendH - 18;
    const yt = niceTicks(lo, hi, Math.max(2, Math.floor(plotH / 40)));
    if (c0.min == null) lo = yt.lo; if (c0.max == null) hi = yt.hi;
    g.font = `400 11px ${FONT}`;
    const axisW = Math.max(...yt.ticks.map((t) => g.measureText(formatValue(t, unit, decimals)).width)) + 8;
    const P = { x: b.x + axisW, y: b.y + 4, w: b.w - axisW - 4, h: plotH - 4 };
    if (P.w < 20 || P.h < 20) return this.note(g, b, "Too small");
    const X = (t) => P.x + ((t - from) / (to - from)) * P.w, Y = (v) => P.y + P.h - ((v - lo) / (hi - lo || 1)) * P.h;
    // Grid and axes.
    g.strokeStyle = this.line; g.lineWidth = 1; g.fillStyle = this.dim; g.textAlign = "right";
    for (const t of yt.ticks) { if (t < lo || t > hi) continue; const y = Math.round(Y(t)) + 0.5; g.beginPath(); g.moveTo(P.x, y); g.lineTo(P.x + P.w, y); g.stroke(); g.fillText(formatValue(t, unit, decimals), P.x - 6, y + 4); }
    g.textAlign = "center";
    for (const { t, label } of timeTicks(from, to, Math.max(2, Math.floor(P.w / 80)))) { const x = Math.round(X(t)) + 0.5; g.beginPath(); g.moveTo(x, P.y); g.lineTo(x, P.y + P.h); g.stroke(); g.fillText(label, x, P.y + P.h + 14); }
    g.textAlign = "left";
    // Threshold lines / areas.
    const tm = c0.custom?.thresholdsStyle?.mode;
    if (tm && tm !== "off" && c0.thresholds?.steps) {
      for (const st of c0.thresholds.steps) if (st.value != null && st.value >= lo && st.value <= hi) {
        g.strokeStyle = color(st.color); g.setLineDash(tm.includes("dashed") ? [4, 4] : []); const y = Y(st.value);
        g.beginPath(); g.moveTo(P.x, y); g.lineTo(P.x + P.w, y); g.stroke(); g.setLineDash([]);
      }
    }
    g.save(); g.beginPath(); g.rect(P.x, P.y - 2, P.w, P.h + 4); g.clip();
    const colors = ss.map((s, i) => seriesColor(p, s, i, cfgs[i]));
    for (let i = ss.length - 1; i >= 0; i--) {
      const s = ss[i], v = vals[i], c = cfgs[i].custom || {}, col = colors[i];
      const style = c.drawStyle || (p.type === "graph" ? (p.bars ? "bars" : p.points && !p.lines ? "points" : "line") : "line");
      const lw = (c.lineWidth ?? (p.type === "graph" ? p.linewidth ?? 1 : 1)) * (THEME.lines || 1);
      const fill = Math.max((c.fillOpacity ?? (p.type === "graph" ? (p.fill ?? 1) * 10 : 0)) / 100, THEME.fill || 0);
      const spanNulls = c.spanNulls === true;
      if (style === "bars") {
        const bw = Math.max(1, (P.w / Math.max(1, v.length)) * 0.8);
        g.fillStyle = alpha(col, Math.max(0.5, fill || 0.8));
        for (let j = 0; j < v.length; j++) if (v[j] != null) { const y = Y(v[j]), y0 = Y(Math.max(lo, stack && i > 0 ? vals[i - 1][j] ?? 0 : 0)); g.fillRect(X(s.times[j]) - bw / 2, Math.min(y, y0), bw, Math.abs(y0 - y)); }
        continue;
      }
      if (style === "points") { g.fillStyle = col; for (let j = 0; j < v.length; j++) if (v[j] != null) { g.beginPath(); g.arc(X(s.times[j]), Y(v[j]), c.pointSize ? c.pointSize / 2 : 2.5, 0, 7); g.fill(); } continue; }
      const segs = []; let seg = [];
      for (let j = 0; j < v.length; j++) {
        if (v[j] == null) { if (!spanNulls && seg.length) { segs.push(seg); seg = []; } continue; }
        seg.push([X(s.times[j]), Y(v[j]), j]);
      }
      if (seg.length) segs.push(seg);
      const stepped = c.lineInterpolation === "stepAfter" || c.lineInterpolation === "stepBefore" || (p.type === "graph" && p.steppedLine);
      const path = (pts) => { g.moveTo(pts[0][0], pts[0][1]); for (let k = 1; k < pts.length; k++) { if (stepped) g.lineTo(pts[k][0], pts[k - 1][1]); g.lineTo(pts[k][0], pts[k][1]); } };
      if (fill > 0) {
        for (const pts of segs) {
          g.beginPath(); path(pts);
          if (stack && i > 0 && vals[i - 1].length === v.length) for (let k = pts.length - 1; k >= 0; k--) g.lineTo(pts[k][0], Y(vals[i - 1][pts[k][2]] ?? lo));
          else { g.lineTo(pts[pts.length - 1][0], Y(Math.max(lo, 0))); g.lineTo(pts[0][0], Y(Math.max(lo, 0))); }
          g.closePath();
          if (c.gradientMode === "opacity" || THEME.gradient) { const gr = g.createLinearGradient(0, P.y, 0, P.y + P.h); gr.addColorStop(0, alpha(col, fill)); gr.addColorStop(1, alpha(col, 0)); g.fillStyle = gr; } else g.fillStyle = alpha(col, fill);
          g.fill();
        }
      }
      if (lw > 0) {
        g.strokeStyle = col; g.lineWidth = lw; g.lineJoin = "round";
        if (c.lineStyle?.fill === "dash") g.setLineDash(c.lineStyle.dash || [10, 10]); else if (c.lineStyle?.fill === "dot") g.setLineDash([1, 4]);
        for (const pts of segs) { g.beginPath(); path(pts); g.stroke(); if (pts.length === 1) { g.fillStyle = col; g.beginPath(); g.arc(pts[0][0], pts[0][1], 2, 0, 7); g.fill(); } }
        g.setLineDash([]);
        if (c.showPoints === "always") { g.fillStyle = col; for (const pts of segs) for (const [px, py] of pts) { g.beginPath(); g.arc(px, py, (c.pointSize || 5) / 2, 0, 7); g.fill(); } }
      }
    }
    g.restore();
    // Legend.
    if (items.length) {
      g.font = `400 11.5px ${FONT}`;
      const ly = b.y + b.h - legendH + 12;
      for (const it of items) {
        const y = ly + it.row * 16;
        if (y > b.y + b.h) break;
        g.fillStyle = colors[it.i]; g.fillRect(b.x + it.x, y - 4, 14, 3);
        g.fillStyle = this.fg; g.fillText(ellipsis(g, it.s.name, it.w - 20), b.x + it.x + 18, y);
      }
    }
    const zone = { kind: "plot", ...P, from, to };
    this.zones.push(zone);
    // Selection being dragged.
    if (this.drag && this.drag.z.x === P.x && this.drag.z.y === P.y) {
      g.fillStyle = alpha("#5794F2", 0.2);
      g.fillRect(Math.min(this.drag.x0, this.drag.x1), P.y, Math.abs(this.drag.x1 - this.drag.x0), P.h);
    }
    // Hover: a line and a tooltip with every series' value there.
    const h = this.hover;
    if (h?.z.kind === "plot" && h.z.x === P.x && h.z.y === P.y && !this.drag) {
      const t = from + ((h.x - P.x) / P.w) * (to - from);
      g.strokeStyle = this.dim; g.lineWidth = 1; g.setLineDash([3, 3]);
      g.beginPath(); g.moveTo(h.x + 0.5, P.y); g.lineTo(h.x + 0.5, P.y + P.h); g.stroke(); g.setLineDash([]);
      const rows = [];
      ss.forEach((s, i) => {
        const tt = s.times; if (!tt.length) return;
        let a = 0, z = tt.length - 1;
        while (a < z) { const m = (a + z) >> 1; tt[m] < t ? (a = m + 1) : (z = m); }
        const j = a > 0 && Math.abs(tt[a - 1] - t) < Math.abs(tt[a] - t) ? a - 1 : a;
        if (Math.abs(tt[j] - t) > (to - from) / 20) return;
        rows.push({ name: s.name, v: s.values[j], c: colors[i], t: tt[j], cfg: cfgs[i] });
        if (vals[i][j] != null) { g.fillStyle = colors[i]; g.beginPath(); g.arc(X(tt[j]), Y(vals[i][j]), 3.5, 0, 7); g.fill(); }
      });
      if (rows.length) {
        rows.sort((a, b2) => (b2.v ?? -Infinity) - (a.v ?? -Infinity));
        const shown = rows.slice(0, 12);
        g.font = `400 11.5px ${FONT}`;
        const lines = shown.map((r) => [r, ellipsis(g, r.name, 220), formatValue(r.v, r.cfg.unit, r.cfg.decimals)]);
        const tw = Math.max(140, ...lines.map(([, n, v]) => g.measureText(n).width + g.measureText(v).width + 40));
        const th = 22 + lines.length * 16 + (rows.length > shown.length ? 14 : 0);
        let tx = h.x + 14, ty = Math.max(4, Math.min(h.y - th / 2, this.vh - th - 4));
        if (tx + tw > this.vw - 4) tx = h.x - tw - 14;
        g.save(); g.shadowColor = "rgba(0,0,0,0.3)"; g.shadowBlur = 8;
        g.fillStyle = this.dark ? "#22252b" : "#ffffff"; roundRect(g, tx, ty, tw, th, 5); g.fill(); g.restore();
        g.strokeStyle = this.line; roundRect(g, tx, ty, tw, th, 5); g.stroke();
        g.fillStyle = this.dim; g.fillText(fmtDate(shown[0].t, true, true), tx + 8, ty + 15);
        lines.forEach(([r, n, v], k) => {
          const y = ty + 31 + k * 16;
          g.fillStyle = r.c; g.fillRect(tx + 8, y - 5, 10, 3);
          g.fillStyle = this.fg; g.fillText(n, tx + 24, y);
          g.textAlign = "right"; g.font = `600 11.5px ${FONT}`; g.fillText(v, tx + tw - 8, y); g.font = `400 11.5px ${FONT}`; g.textAlign = "left";
        });
        if (rows.length > shown.length) { g.fillStyle = this.dim; g.fillText(`+${rows.length - shown.length} more`, tx + 24, ty + th - 6); }
      }
    }
  },

  stat(g, b, p, data) {
    const vals = reducedValues(p, data);
    if (!vals.length) return this.note(g, b, "No data");
    const o = p.options || {};
    const n = vals.length, horiz = o.orientation === "horizontal" || (o.orientation !== "vertical" && b.w > b.h * 1.6 && n > 1);
    const cols = horiz ? n : 1, rws = horiz ? 1 : n;
    const cw = b.w / cols, ch = b.h / rws;
    vals.forEach((v, i) => {
      const cx = b.x + (i % cols) * cw, cy = b.y + Math.floor(i / cols) * ch;
      const col = v.color;
      const colorMode = o.colorMode || "value";
      if (colorMode === "background" || colorMode === "background_solid") {
        g.fillStyle = colorMode === "background" ? alpha(col, 0.85) : col; roundRect(g, cx + 2, cy + 2, cw - 4, ch - 4, 3); g.fill();
      }
      // Sparkline.
      if ((o.graphMode ?? "area") === "area" && v.series && v.series.values.length > 1 && ch > 50) {
        const s = v.series, nv = nums(s.values); const mn = Math.min(...nv), mx = Math.max(...nv);
        const { from, to } = this.range;
        g.beginPath();
        let first = true;
        s.values.forEach((y, j) => { if (y == null || isNaN(y)) return; const px = cx + ((s.times[j] - from) / (to - from)) * cw, py = cy + ch - 4 - ((y - mn) / (mx - mn || 1)) * ch * 0.4; first ? g.moveTo(px, py) : g.lineTo(px, py); first = false; });
        const lineCol = colorMode === "background" || colorMode === "background_solid" ? "rgba(255,255,255,0.5)" : col;
        g.strokeStyle = lineCol; g.lineWidth = 1.5; g.stroke();
        g.lineTo(cx + cw, cy + ch); g.lineTo(cx, cy + ch); g.closePath(); g.fillStyle = alpha(col.startsWith("#") ? col : "#ffffff", 0.18); g.fill();
      }
      const text = v.text;
      const showName = (o.textMode === "value_and_name" || (o.textMode !== "value" && o.textMode !== "none" && n > 1)) && v.name;
      const nameH = showName ? Math.min(16, ch * 0.18) : 0;
      let size = Math.min(ch * (showName ? 0.42 : 0.55), 64);
      g.font = `500 ${size}px ${FONT}`;
      const tw = g.measureText(text).width;
      if (tw > cw * 0.9) { size *= (cw * 0.9) / tw; g.font = `500 ${size}px ${FONT}`; }
      const onBg = colorMode === "background" || colorMode === "background_solid";
      g.textAlign = o.justifyMode === "center" || n === 1 || !horiz ? "center" : "center";
      if (showName) { g.font = `400 ${Math.max(10, nameH)}px ${FONT}`; g.fillStyle = onBg ? "#fff" : this.fg; g.fillText(ellipsis(g, v.name, cw - 10), cx + cw / 2, cy + ch / 2 - size / 2 - 2); g.font = `500 ${size}px ${FONT}`; }
      g.fillStyle = onBg ? "#fff" : colorMode === "none" ? this.fg : col;
      g.fillText(text, cx + cw / 2, cy + ch / 2 + size * 0.35 + nameH / 2);
      g.textAlign = "left";
    });
  },

  gauge(g, b, p, data) {
    const vals = reducedValues(p, data);
    if (!vals.length) return this.note(g, b, "No data");
    const n = vals.length, horiz = b.w / n >= b.h * 0.7;
    const cols = horiz ? n : Math.ceil(n / Math.max(1, Math.floor(b.h / (b.w * 0.8)))) || 1;
    const rws = Math.ceil(n / cols);
    const cw = b.w / cols, ch = b.h / rws;
    vals.forEach((v, i) => {
      const cx = b.x + (i % cols) * cw + cw / 2, cyTop = b.y + Math.floor(i / cols) * ch;
      const nameH = n > 1 ? 16 : 0;
      const r = Math.max(10, Math.min(cw / 2 - 8, (ch - nameH - 8) / 1.15));
      const cy = cyTop + nameH + r + 4;
      const a0 = Math.PI * 0.75, a1 = Math.PI * 2.25;
      const { min, max } = v;
      const frac = Math.max(0, Math.min(1, ((v.value ?? min) - min) / (max - min || 1)));
      const thick = r * 0.2;
      // Threshold band outside, value arc inside.
      if (p.options?.showThresholdMarkers !== false && v.cfg.thresholds?.steps?.length) {
        const steps = v.cfg.thresholds.steps;
        steps.forEach((s, k) => {
          const sv = k === 0 ? min : Math.max(min, s.value), ev = k + 1 < steps.length ? Math.min(max, steps[k + 1].value) : max;
          if (ev <= sv) return;
          g.beginPath(); g.strokeStyle = color(s.color); g.lineWidth = thick * 0.3;
          g.arc(cx, cy, r, a0 + ((sv - min) / (max - min || 1)) * (a1 - a0), a0 + ((ev - min) / (max - min || 1)) * (a1 - a0)); g.stroke();
        });
      }
      g.lineCap = "butt";
      g.beginPath(); g.strokeStyle = this.dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)"; g.lineWidth = thick; g.arc(cx, cy, r - thick * 0.75, a0, a1); g.stroke();
      g.beginPath(); g.strokeStyle = v.color; g.arc(cx, cy, r - thick * 0.75, a0, a0 + frac * (a1 - a0)); g.stroke();
      let size = Math.min(r * 0.5, 40);
      g.font = `500 ${size}px ${FONT}`;
      const tw = g.measureText(v.text).width;
      if (tw > r * 1.4) { size *= (r * 1.4) / tw; g.font = `500 ${size}px ${FONT}`; }
      g.fillStyle = v.color; g.textAlign = "center"; g.fillText(v.text, cx, cy + size * 0.35);
      if (nameH) { g.font = `400 12px ${FONT}`; g.fillStyle = this.fg; g.fillText(ellipsis(g, v.name, cw - 8), cx, cyTop + 12); }
      g.textAlign = "left";
    });
  },

  bargauge(g, b, p, data) {
    const vals = reducedValues(p, data);
    if (!vals.length) return this.note(g, b, "No data");
    const o = p.options || {};
    const vertical = o.orientation === "vertical" || (o.orientation === "auto" || !o.orientation) && b.w > b.h * 1.5 && vals.length > 1;
    const n = vals.length;
    g.font = `400 12px ${FONT}`;
    if (!vertical) {
      const rowH = Math.min(b.h / n, 60), nameW = Math.min(b.w * 0.35, Math.max(...vals.map((v) => g.measureText(v.name).width)) + 10);
      const valW = Math.max(...vals.map((v) => g.measureText(v.text).width)) + 12;
      vals.forEach((v, i) => {
        const y = b.y + i * rowH, bh = Math.max(4, rowH - 6), bx = b.x + (n > 1 ? nameW : 0), bw = b.w - (n > 1 ? nameW : 0) - valW;
        const frac = Math.max(0, Math.min(1, ((v.value ?? v.min) - v.min) / (v.max - v.min || 1)));
        if (n > 1) { g.fillStyle = this.fg; g.fillText(ellipsis(g, v.name, nameW - 8), b.x, y + bh / 2 + 4); }
        g.fillStyle = this.dark ? "rgba(255,255,255,0.06)" : "rgba(0,0,0,0.06)"; g.fillRect(bx, y, bw, bh);
        if (o.displayMode === "lcd") {
          const cells = Math.max(4, Math.floor(bw / 12));
          for (let k = 0; k < cells; k++) { const cv = v.min + ((k + 0.5) / cells) * (v.max - v.min); g.fillStyle = alpha(thresholdColor(cv, v.cfg.thresholds, v.color), k / cells < frac ? 1 : 0.15); g.fillRect(bx + k * (bw / cells) + 1, y, bw / cells - 2, bh); }
        } else if (o.displayMode === "gradient") {
          const gr = g.createLinearGradient(bx, 0, bx + bw, 0); gr.addColorStop(0, alpha(v.color, 0.3)); gr.addColorStop(1, v.color); g.fillStyle = gr; g.fillRect(bx, y, bw * frac, bh);
        } else { g.fillStyle = v.color; g.fillRect(bx, y, bw * frac, bh); }
        g.fillStyle = v.color; g.textAlign = "right"; g.font = `500 ${Math.min(18, bh * 0.6)}px ${FONT}`; g.fillText(v.text, b.x + b.w, y + bh / 2 + 5); g.textAlign = "left"; g.font = `400 12px ${FONT}`;
      });
    } else {
      const colW = b.w / n;
      vals.forEach((v, i) => {
        const x = b.x + i * colW + 4, w = colW - 8, top = b.y + 18, bot = b.y + b.h - 16, hgt = bot - top;
        const frac = Math.max(0, Math.min(1, ((v.value ?? v.min) - v.min) / (v.max - v.min || 1)));
        g.fillStyle = this.dark ? "rgba(255,255,255,0.06)" : "rgba(0,0,0,0.06)"; g.fillRect(x, top, w, hgt);
        g.fillStyle = v.color; g.fillRect(x, bot - hgt * frac, w, hgt * frac);
        g.textAlign = "center"; g.fillText(ellipsis(g, v.text, w), x + w / 2, b.y + 12);
        g.fillStyle = this.fg; g.fillText(ellipsis(g, v.name, w), x + w / 2, b.y + b.h - 2); g.textAlign = "left";
      });
    }
  },

  barchart(g, b, p, data) {
    // A table: a string (or time) field for the categories, number fields for the bars.
    const t = data.tables.find((t) => t.fields.some((f) => f.type === "number"));
    if (!t) return this.note(g, b, "No data");
    const catF = t.fields.find((f) => f.type === "string") || t.fields.find((f) => f.type === "time");
    const numF = t.fields.filter((f) => f.type === "number");
    const cats = catF ? catF.values.map((v) => (catF.type === "time" ? fmtDate(v, (this.range.to - this.range.from) > 864e5) : String(v))) : numF[0].values.map((_, i) => String(i + 1));
    const cfg = fieldConfig(p, { name: numF[0].name, config: numF[0].config || {} });
    let hi = 0, lo = 0;
    for (const f of numF) for (const v of f.values) if (typeof v === "number") { hi = Math.max(hi, v); lo = Math.min(lo, v); }
    const horiz = p.options?.orientation === "horizontal";
    const legendH = numF.length > 1 && legendOn(p) ? 18 : 0;
    const yt = niceTicks(lo, hi, 4);
    g.font = `400 11px ${FONT}`;
    const axisW = horiz ? Math.min(b.w * 0.3, Math.max(...cats.map((c) => g.measureText(c).width)) + 8) : Math.max(...yt.ticks.map((v) => g.measureText(formatValue(v, cfg.unit, cfg.decimals)).width)) + 8;
    const P = { x: b.x + axisW, y: b.y + 4, w: b.w - axisW - 4, h: b.h - 22 - legendH };
    const span = yt.hi - yt.lo || 1;
    const group = (horiz ? P.h : P.w) / Math.max(1, cats.length);
    const bw = (group * (p.options?.groupWidth ?? 0.7)) / numF.length;
    g.strokeStyle = this.line; g.fillStyle = this.dim;
    for (const v of yt.ticks) {
      if (horiz) { const x = P.x + ((v - yt.lo) / span) * P.w; g.beginPath(); g.moveTo(x, P.y); g.lineTo(x, P.y + P.h); g.stroke(); g.textAlign = "center"; g.fillText(formatValue(v, cfg.unit, cfg.decimals), x, P.y + P.h + 14); }
      else { const y = P.y + P.h - ((v - yt.lo) / span) * P.h; g.beginPath(); g.moveTo(P.x, y); g.lineTo(P.x + P.w, y); g.stroke(); g.textAlign = "right"; g.fillText(formatValue(v, cfg.unit, cfg.decimals), P.x - 6, y + 4); }
    }
    const every = Math.max(1, Math.ceil(cats.length / Math.max(1, (horiz ? P.h / 14 : P.w / 60))));
    cats.forEach((c, i) => {
      if (i % every) return;
      g.fillStyle = this.dim;
      if (horiz) { g.textAlign = "right"; g.fillText(ellipsis(g, c, axisW - 8), P.x - 6, P.y + group * (i + 0.5) + 4); }
      else { g.textAlign = "center"; g.fillText(ellipsis(g, c, group * every - 4), P.x + group * (i + 0.5), P.y + P.h + 14); }
    });
    g.textAlign = "left";
    numF.forEach((f, k) => {
      const fc = fieldConfig(p, { name: f.config?.displayName || f.name, config: f.config || {} });
      f.values.forEach((v, i) => {
        if (typeof v !== "number") return;
        const col = fc.color?.mode === "thresholds" ? thresholdColor(v, fc.thresholds, PALETTE[k]) : fc.color?.mode === "fixed" ? color(fc.color.fixedColor) : PALETTE[k % PALETTE.length];
        g.fillStyle = alpha(col, (fc.custom?.fillOpacity ?? 80) / 100);
        const z = (0 - yt.lo) / span, e = (v - yt.lo) / span;
        const off = group * (i + 0.5) - (bw * numF.length) / 2 + k * bw;
        if (horiz) g.fillRect(P.x + Math.min(z, e) * P.w, P.y + off, Math.abs(e - z) * P.w, bw - 1);
        else g.fillRect(P.x + off, P.y + P.h - Math.max(z, e) * P.h, bw - 1, Math.abs(e - z) * P.h);
      });
    });
    if (legendH) { let x = b.x; numF.forEach((f, k) => { const nm = f.config?.displayName || f.name; g.fillStyle = PALETTE[k % PALETTE.length]; g.fillRect(x, b.y + b.h - 8, 12, 3); g.fillStyle = this.fg; g.fillText(nm, x + 16, b.y + b.h - 3); x += g.measureText(nm).width + 30; }); }
  },

  piechart(g, b, p, data) {
    const vals = reducedValues(p, data, true).filter((v) => typeof v.value === "number" && v.value > 0);
    if (!vals.length) return this.note(g, b, "No data");
    const total = vals.reduce((a, v) => a + v.value, 0);
    const legend = legendOn(p) && b.w > 220;
    const lw = legend ? Math.min(b.w * 0.4, 180) : 0;
    const r = Math.max(10, Math.min((b.w - lw) / 2, b.h / 2) - 6), cx = b.x + (b.w - lw) / 2, cy = b.y + b.h / 2;
    let a = -Math.PI / 2;
    vals.forEach((v, i) => {
      const da = (v.value / total) * Math.PI * 2;
      g.beginPath(); g.moveTo(cx, cy); g.arc(cx, cy, r, a, a + da); g.closePath();
      g.fillStyle = v.fixed ? v.color : PALETTE[i % PALETTE.length]; g.fill();
      g.strokeStyle = this.dark ? "#181b1f" : "#fff"; g.lineWidth = 1; g.stroke();
      a += da;
    });
    if (p.options?.pieType === "donut") { g.save(); g.globalCompositeOperation = "destination-out"; g.beginPath(); g.arc(cx, cy, r * 0.6, 0, 7); g.fill(); g.restore(); }
    if (legend) {
      g.font = `400 11.5px ${FONT}`;
      vals.slice(0, Math.floor(b.h / 16)).forEach((v, i) => {
        const y = b.y + 12 + i * 16, x = b.x + b.w - lw + 6;
        g.fillStyle = v.fixed ? v.color : PALETTE[i % PALETTE.length]; g.fillRect(x, y - 8, 10, 10);
        g.fillStyle = this.fg; g.fillText(ellipsis(g, `${v.name}  ${Math.round((v.value / total) * 100)}%`, lw - 22), x + 16, y + 1);
      });
    }
  },

  table(g, b, p, data, x) {
    const t = data.tables[x.tableIndex || 0];
    if (!t) return this.note(g, b, "No data");
    const fields = t.fields.filter((f) => !f.config?.custom?.hidden);
    const rows = rowsOf({ fields });
    const cfgs = fields.map((f) => fieldConfig(p, { name: f.config?.displayName || f.name, config: f.config || {} }));
    g.font = `400 12px ${FONT}`;
    const cell = (f, v, c) => (v == null ? "" : f.type === "time" ? fmtDate(Date.parse(v) || v, true, true) : f.type === "number" ? formatValue(v, c.unit, c.decimals) : String(v));
    const widths = fields.map((f, i) => Math.min(300, Math.max(g.measureText(f.config?.displayName || f.name).width + 16, ...rows.slice(0, 50).map((r) => g.measureText(cell(f, r[i], cfgs[i])).width + 16))));
    const sum = widths.reduce((a, w) => a + w, 0);
    const k = sum < b.w ? b.w / sum : 1;
    const H = 26;
    g.fillStyle = this.dark ? "rgba(255,255,255,0.05)" : "rgba(0,0,0,0.04)"; g.fillRect(b.x, b.y, b.w, H);
    let cx = b.x;
    g.font = `600 12px ${FONT}`;
    fields.forEach((f, i) => { g.fillStyle = "#6E9FFF"; g.fillText(ellipsis(g, f.config?.displayName || f.name, widths[i] * k - 12), cx + 6, b.y + 17); cx += widths[i] * k; });
    g.font = `400 12px ${FONT}`;
    const fit = Math.floor((b.h - H) / H);
    rows.slice(0, fit).forEach((r, j) => {
      const y = b.y + H + j * H;
      g.strokeStyle = this.line; g.beginPath(); g.moveTo(b.x, y + 0.5); g.lineTo(b.x + b.w, y + 0.5); g.stroke();
      cx = b.x;
      fields.forEach((f, i) => {
        const c = cfgs[i], v = r[i];
        const mode = c.custom?.cellOptions?.type || c.custom?.displayMode;
        const col = f.type === "number" ? thresholdColor(v, c.thresholds, null) : null;
        if (col && /background/.test(mode || "")) { g.fillStyle = alpha(col, 0.7); g.fillRect(cx, y + 1, widths[i] * k, H - 1); g.fillStyle = "#fff"; }
        else g.fillStyle = col && /color-text/.test(mode || "") ? col : this.fg;
        if (f.type === "number") { g.textAlign = "right"; g.fillText(ellipsis(g, cell(f, v, c), widths[i] * k - 12), cx + widths[i] * k - 6, y + 17); g.textAlign = "left"; }
        else g.fillText(ellipsis(g, cell(f, v, c), widths[i] * k - 12), cx + 6, y + 17);
        cx += widths[i] * k;
      });
    });
    if (rows.length > fit) { g.fillStyle = this.dim; g.textAlign = "right"; g.fillText(`${fit} of ${rows.length} rows`, b.x + b.w - 4, b.y + b.h - 2); g.textAlign = "left"; }
  },

  logs(g, b, p, data) {
    if (!data.logs.length) return this.note(g, b, "No logs");
    g.font = `400 11.5px ui-monospace, Menlo, monospace`;
    const fit = Math.floor(b.h / 16);
    data.logs.slice(0, fit).forEach((l, i) => {
      const y = b.y + 12 + i * 16;
      const lvl = /\b(error|err|fatal|crit)/i.test(l.line) ? "#F2495C" : /\bwarn/i.test(l.line) ? "#FF9830" : /\b(debug|trace)/i.test(l.line) ? "#5794F2" : "#73BF69";
      g.fillStyle = lvl; g.fillRect(b.x, y - 9, 3, 12);
      g.fillStyle = this.dim; const ts = p.options?.showTime === false ? "" : fmtDate(l.time, false, true) + "  ";
      g.fillText(ts, b.x + 8, y);
      g.fillStyle = this.fg; g.fillText(ellipsis(g, l.line.replace(/\s+/g, " "), b.w - 8 - g.measureText(ts).width), b.x + 8 + g.measureText(ts).width, y);
    });
  },
};

/** What stat, gauge, bar gauge and pie panels show: one value per series (or per field / row), reduced. */
function reducedValues(p, data, forPie) {
  const ro = p.options?.reduceOptions || {};
  const calc = (ro.calcs && ro.calcs[0]) || (p.type === "singlestat" ? (p.valueName === "current" ? "lastNotNull" : p.valueName) : "lastNotNull");
  const out = [];
  const add = (name, value, cfg, series) => {
    const unit = cfg.unit, dec = cfg.decimals;
    const min = cfg.min ?? (p.type === "gauge" || p.type === "bargauge" ? 0 : 0);
    const max = cfg.max ?? (unit === "percent" ? 100 : unit === "percentunit" ? 1 : Math.max(100, typeof value === "number" ? value : 0));
    let text = formatValue(value, unit, dec);
    const map = mapValue(value, cfg.mappings);
    let col = cfg.color?.mode === "fixed" ? color(cfg.color.fixedColor) : thresholdColor(value, cfg.thresholds, "#73BF69");
    if (map) { if (map.text != null) text = map.text; if (map.color) col = color(map.color); }
    if (cfg.color?.mode?.startsWith("palette") && forPie) col = null;
    out.push({ name, value, text, color: col || "#73BF69", fixed: !!(cfg.color?.mode === "fixed" || map?.color), min, max, cfg, series });
  };
  if (ro.values) {
    // Every row: "All values".
    for (const s of data.series) { const cfg = fieldConfig(p, s); s.values.forEach((v, i) => add(fmtDate(s.times[i]), v, cfg)); }
    return out.slice(0, ro.limit || 50);
  }
  if (data.series.length) {
    for (const s of data.series) add(s.name, reduce(s.values, calc), fieldConfig(p, s), s);
  } else {
    // A table without time: each number field, or each row when there's a string field.
    for (const t of data.tables) {
      const str = t.fields.find((f) => f.type === "string");
      for (const f of t.fields.filter((f) => f.type === "number")) {
        const cfg = fieldConfig(p, { name: f.name, config: f.config || {} });
        if (str && f.values.length > 1) f.values.forEach((v, i) => add(String(str.values[i]), v, cfg));
        else add(f.config?.displayName || f.name, reduce(f.values, calc), cfg);
      }
    }
  }
  return out.slice(0, 100);
}

function mapValue(v, mappings) {
  for (const m of mappings || []) {
    const o = m.options || {};
    if (m.type === "value" && v != null && o[String(v)]) return o[String(v)];
    if (m.type === "range" && typeof v === "number" && (o.from == null || v >= o.from) && (o.to == null || v <= o.to)) return o.result;
    if (m.type === "special" && ((o.match === "null" && v == null) || (o.match === "nan" && Number.isNaN(v)) || (o.match === "null+nan" && (v == null || Number.isNaN(v))))) return o.result;
  }
  return null;
}

// ---------- the tab kind and the command ----------

paw.tab("dashboard", { label: "Grafana", prompt: false }, (ctx) => new GrafanaTab(ctx));

async function openTab(state) {
  const t = [...tabs].find((x) => x.shown) || [...tabs][0];
  if (t) {
    if (state?.uid) await t.open(state.link || state.uid); else await t.showList(state?.query || "");
    return;
  }
  await paw.openTab("dashboard", { state: state?.link ? (await resolveDashboard(state.link)) : state, title: "Grafana", split: "right" });
}

paw.command("grafana", { description: "your Grafana dashboards in a tab: /grafana setup <url> [--name n], /grafana use <name>, /grafana [dashboard]", usage: "[setup <url> [--name n] | instances | use <name> | logout [name] | [name:]<dashboard, uid or link>]" }, async (args) => {
  let a = String(args || "").trim();
  const [cmd, ...rest] = a.split(/\s+/);
  await loadConfig();
  if (cmd === "setup") {
    const noToken = rest.includes("--no-token");
    const ni = rest.indexOf("--name");
    const given = ni >= 0 ? rest[ni + 1] : null;
    if (ni >= 0 && !given) throw new Error("--name needs a name: /grafana setup <url> --name prod");
    const url = normalizeUrl(rest.filter((x, k) => x !== "--no-token" && (ni < 0 || (k !== ni && k !== ni + 1))).join(" "));
    // The same URL again: that instance, its name kept (unless renamed).
    const same = Object.entries(instances).find(([, i]) => i.url === url)?.[0];
    const name = given ? cleanName(given) : same || nameFor(url);
    if (instances[name] && instances[name].url !== url && !given) throw new Error(`An instance “${name}” is at ${instances[name].url}: give this one a name with --name`);
    const prev = instances[name];
    const secret = prev?.secret || (Object.keys(instances).length ? "token-" + name : SECRET);
    if (Object.values(instances).some((i) => i !== prev && i.secret === secret)) throw new Error("Choose another name");
    if (!noToken) {
      const ok = await paw.http.askSecret(secret, url, {
        label: `Grafana service account token (${name})`,
        detail: "In Grafana: Administration › Users and access › Service accounts › Add service account (Viewer is enough) › Add service account token.",
      });
      if (!ok) return "Grafana isn't set up: no token was given. (For an instance anyone can read: `/grafana setup " + url + " --no-token`.)";
    } else await paw.http.forgetSecret(secret).catch(() => {});
    const oldCur = current;
    instances[name] = { url, auth: !noToken, secret };
    if (same && same !== name) delete instances[same];
    pickCurrent(name);
    try {
      const health = await api("/api/health").catch(() => null);
      const hits = await search("", 5000);
      await saveInstances();
      for (const t of tabs) { t.list = null; t.filter = ""; t.st.uid = null; t.start(); }
      const n = Object.keys(instances).length;
      return `✓ **Grafana** “${name}” at ${url}${health?.version ? ` (version ${health.version})` : ""}: ${hits.length} dashboards. \`/grafana\` shows them.` + (n > 1 ? ` ${n} instances: \`/grafana instances\`, \`/grafana use <name>\`.` : "");
    } catch (e) {
      if (prev) instances[name] = prev; else delete instances[name];
      pickCurrent(oldCur);
      throw new Error(`Couldn't use Grafana at ${url}: ${e.message}`);
    }
  }
  if (cmd === "instances") {
    const l = instanceList();
    if (!l.length) return "No Grafana instance yet: `/grafana setup https://your-grafana`.";
    return l.map((i) => `- ${i.current ? "**" + i.name + "** (current)" : i.name}: ${i.url}`).join("\n") + "\n\n`/grafana use <name>` switches.";
  }
  if (cmd === "use") {
    const n = instanceFor(rest.join(" "));
    if (!n) return `No instance “${rest.join(" ")}”. ` + (instanceList().length ? "There are: " + instanceList().map((i) => "`" + i.name + "`").join(", ") : "");
    await useInstance(n);
    if (!tabs.size) await openTab(null);
    return `Grafana: **${n}** (${instances[n].url}).`;
  }
  if (cmd === "logout") {
    const n = rest.length ? instanceFor(rest.join(" ")) : current;
    if (!n) return rest.length ? `No instance “${rest.join(" ")}”.` : "No Grafana instance is set up.";
    await paw.http.forgetSecret(instances[n].secret || SECRET).catch(() => {});
    delete instances[n];
    pickCurrent(current === n ? null : current);
    await saveInstances();
    for (const t of tabs) { t.list = null; t.st.uid = null; t.start(); }
    return `Grafana “${n}” and its token are gone.` + (config ? ` Now: **${config.name}**.` : "");
  }
  if (!config) return "Grafana isn't set up yet: `/grafana setup https://your-grafana` (Paw asks for a service account token, keeps it in the Keychain and only sends it to that host).";
  // name:dashboard, or a link to one of the instances.
  const pre = /^([a-z0-9_-]+):(?!\/\/)(.*)$/i.exec(a);
  if (pre && instances[pre[1].toLowerCase()]) { await useInstance(pre[1].toLowerCase()); a = pre[2].trim(); }
  else if (/^https?:/i.test(a)) {
    const n = instanceFor(a);
    if (!n) return `That link isn't on a Grafana instance Paw knows: \`/grafana setup ${normalizeUrl(a)} --name <name>\` first.`;
    await useInstance(n);
  }
  if (!a) { await openTab(null); return ""; }
  try {
    const r = await resolveDashboard(a);
    if (tabs.size) await openTab(/^https?:/.test(a) ? { link: a } : { uid: r.uid });
    else await paw.openTab("dashboard", { state: { uid: r.uid, from: r.from, to: r.to, vars: r.vars, refresh: r.refresh }, title: "Grafana", split: "right" });
    return "";
  } catch (e) {
    if (!e.hits) throw e;
    if (!e.hits.length) return e.message + ".";
    await openTab({ query: a });
    return `${e.message}:\n\n` + e.hits.slice(0, 20).map((d) => `- **${d.title}** (${d.folder}): \`/grafana ${d.uid}\``).join("\n");
  }
});
