// File Browser: folders and images in a tab of their own, or in a pane beside
// another tab (a split). Paw's /open hands it what it shows:
//
//   /open                 this tab's folder
//   /open <folder>        a folder: its files and folders as icons, pictures
//                         as thumbnails, like Finder
//   /open <image>         an image (a path or URL): JPEG, PNG, GIF (animated
//                         too), WebP, SVG, AVIF, BMP, ICO, and on macOS TIFF and HEIC
//   /open <URL> <URL> …   web images together, as thumbnails
//
// In a folder: click to select, double-click (or Return, or ⌘↓) to open: a
// folder goes in, an image shows here, a text file opens in the terminal's
// editor, anything else in its app. ⌘↑ or Backspace: the folder it's in;
// ⌘[ and ⌘]: back and forward; type a name's first letters to jump to it;
// + / −, ⌘-scroll or a pinch: bigger or smaller icons. The path bar's folders
// can be clicked. Sort by name, date or size; hidden files on a button.
//
// An image: zoom with the buttons, + / − / 0 (fit) / 1 (100 %), ⌘+ / ⌘−, a
// pinch or ⌘-scroll; drag or scroll to move around; double-click switches
// between fit and 100 %; ← and → go to the previous and next image in the
// folder; Esc or Backspace goes back to the folder.
//
// The tab's prompt takes a path or URL, and files can be dropped on it.
// Paw lists the folders, reads the files and downloads the images (the
// "files" and "images" permissions); this plugin never touches the network
// or the disk itself.

const KEY = "files";
const T = {
  en: {},
  de: {
    "File Browser": "Dateibrowser",
    "A path or URL: a folder, an image or any file… (or drop one here)": "Ein Pfad oder eine URL: ein Ordner, ein Bild oder eine Datei… (oder hierher ziehen)",
    "Fit": "Einpassen",
    "Fit in the view (0)": "In die Ansicht einpassen (0)",
    "Actual size (1)": "Originalgröße (1)",
    "Zoom out (−)": "Verkleinern (−)",
    "Zoom in (+)": "Vergrößern (+)",
    "Previous image in the folder (←)": "Vorheriges Bild im Ordner (←)",
    "Next image in the folder (→)": "Nächstes Bild im Ordner (→)",
    "Type a path or URL below, or drop a file here.": "Gib unten einen Pfad oder eine URL ein oder zieh eine Datei hierher.",
    "Loading {name}…": "{name} wird geladen…",
    "{n} frames": "{n} Bilder",
    "Couldn't open {source}": "{source} konnte nicht geöffnet werden",
    "{n} images": "{n} Bilder",
    "1 image": "1 Bild",
    "{n} items": "{n} Objekte",
    "1 item": "1 Objekt",
    "the first {n} shown": "die ersten {n} gezeigt",
    "Folder": "Ordner",
    "Back to the folder (Esc)": "Zurück zum Ordner (Esc)",
    "Back to the images (Esc)": "Zurück zu den Bildern (Esc)",
    "Back ({key})": "Zurück ({key})",
    "Forward ({key})": "Vorwärts ({key})",
    "The folder it's in ({key})": "Der übergeordnete Ordner ({key})",
    "Name": "Name",
    "Date": "Datum",
    "Size": "Größe",
    "Sorted by name, date or size (click to change)": "Nach Name, Datum oder Größe sortiert (klicken zum Wechseln)",
    "Hidden": "Versteckte",
    "Show hidden files": "Versteckte Dateien zeigen",
    "Smaller icons (−)": "Kleinere Symbole (−)",
    "Bigger icons (+)": "Größere Symbole (+)",
    "Open this folder in Finder": "Diesen Ordner im Finder öffnen",
    "Open this folder in your file manager": "Diesen Ordner in deinem Dateimanager öffnen",
    "Files": "Dateien",
    "This folder is empty": "Dieser Ordner ist leer",
    "No images": "Keine Bilder",
    "{name} is open in your editor": "{name} ist in deinem Editor geöffnet",
    "{name} is open in its app": "{name} ist in seiner App geöffnet",
  },
  tr: {
    "File Browser": "Dosya Tarayıcı",
    "A path or URL: a folder, an image or any file… (or drop one here)": "Bir yol veya URL: bir klasör, bir görsel ya da herhangi bir dosya… (ya da buraya bırakın)",
    "Fit": "Sığdır",
    "Fit in the view (0)": "Görünüme sığdır (0)",
    "Actual size (1)": "Gerçek boyut (1)",
    "Zoom out (−)": "Uzaklaştır (−)",
    "Zoom in (+)": "Yakınlaştır (+)",
    "Previous image in the folder (←)": "Klasördeki önceki görsel (←)",
    "Next image in the folder (→)": "Klasördeki sonraki görsel (→)",
    "Type a path or URL below, or drop a file here.": "Aşağıya bir yol veya URL yazın ya da buraya bir dosya bırakın.",
    "Loading {name}…": "{name} yükleniyor…",
    "{n} frames": "{n} kare",
    "Couldn't open {source}": "{source} açılamadı",
    "{n} images": "{n} görsel",
    "1 image": "1 görsel",
    "{n} items": "{n} öğe",
    "1 item": "1 öğe",
    "the first {n} shown": "ilk {n} tanesi gösteriliyor",
    "Folder": "Klasör",
    "Back to the folder (Esc)": "Klasöre dön (Esc)",
    "Back to the images (Esc)": "Görsellere dön (Esc)",
    "Back ({key})": "Geri ({key})",
    "Forward ({key})": "İleri ({key})",
    "The folder it's in ({key})": "Üst klasör ({key})",
    "Name": "Ad",
    "Date": "Tarih",
    "Size": "Boyut",
    "Sorted by name, date or size (click to change)": "Ada, tarihe veya boyuta göre sıralı (değiştirmek için tıklayın)",
    "Hidden": "Gizli",
    "Show hidden files": "Gizli dosyaları göster",
    "Smaller icons (−)": "Daha küçük simgeler (−)",
    "Bigger icons (+)": "Daha büyük simgeler (+)",
    "Open this folder in Finder": "Bu klasörü Finder'da aç",
    "Open this folder in your file manager": "Bu klasörü dosya yöneticinizde açın",
    "Files": "Dosyalar",
    "This folder is empty": "Bu klasör boş",
    "No images": "Görsel yok",
    "{name} is open in your editor": "{name} düzenleyicinizde açık",
    "{name} is open in its app": "{name} kendi uygulamasında açık",
  },
};
const t = (text, vars) => {
  const s = (T[paw.language] || {})[text] || text;
  return vars ? s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : s;
};

const IS_MAC = /Mac/i.test((self.navigator && (navigator.platform || navigator.userAgent)) || "");
const MOD = IS_MAC ? "⌘" : "Ctrl+";
const LOCALE = { de: "de-DE", tr: "tr-TR" }[paw.language] || "en-US";
const fmtSize = (n) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(n < 10240 ? 1 : 0)} KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB` : `${(n / 1073741824).toFixed(1)} GB`);
const fmtDate = (ms) => { try { return new Date(ms).toLocaleString(LOCALE, { dateStyle: "medium", timeStyle: "short" }); } catch (e) { return new Date(ms).toISOString().slice(0, 16).replace("T", " "); } };
const TYPE = { "image/png": "PNG", "image/jpeg": "JPEG", "image/gif": "GIF", "image/webp": "WebP", "image/svg+xml": "SVG", "image/avif": "AVIF",
  "image/bmp": "BMP", "image/x-icon": "ICO", "image/tiff": "TIFF", "image/heic": "HEIC" };
const MAX_SCALE = 64;
const STEP = 1.25;

// The browser's grid: icon size (prefs.tile) between min and max.
const TILE = { min: 56, max: 320, start: 104, gap: 14, pad: 16, label: 22 };
const BAR = 34; // the path bar's height

// Kept between launches (paw.storage): how folders are shown.
const prefs = { sort: "name", hidden: false, tile: TILE.start };
const prefsReady = paw.storage.get("prefs").then((p) => {
  if (!p || typeof p !== "object") return;
  if (["name", "date", "size"].includes(p.sort)) prefs.sort = p.sort;
  prefs.hidden = !!p.hidden;
  if (Number(p.tile)) prefs.tile = Math.round(Math.min(TILE.max, Math.max(TILE.min, Number(p.tile))));
}).catch(() => {});
const savePrefs = () => paw.storage.set("prefs", { ...prefs }).catch(() => {});

// ---------- animated GIFs ----------
// The window decodes an image's first frame; a GIF's frames are decoded
// here (LZW, disposal, transparency) and played on the canvas.

/** A GIF's frames ({ data: RGBA, delay ms }), or null when it has one frame
 *  or would take too much memory to keep. */
function gifFrames(buf) {
  const b = new Uint8Array(buf);
  if (b.length < 13) return null;
  const W = b[6] | (b[7] << 8), H = b[8] | (b[9] << 8);
  if (!W || !H) return null;
  const budget = 60e6; // pixels kept across all frames (×4 bytes)
  let p = 13;
  const table = (flags) => (flags & 0x80 ? 3 * (1 << ((flags & 7) + 1)) : 0);
  const gct = b.subarray(p, p + table(b[10]));
  p += gct.length;
  const frames = [];
  const screen = new Uint8ClampedArray(W * H * 4);
  let gce = { delay: 0, transparent: -1, disposal: 0 };
  const blocks = () => {
    const parts = [];
    let n = 0;
    while (p < b.length && b[p]) { const len = b[p]; parts.push(b.subarray(p + 1, p + 1 + len)); n += len; p += len + 1; }
    p++;
    const out = new Uint8Array(n);
    let o = 0;
    for (const part of parts) { out.set(part, o); o += part.length; }
    return out;
  };
  while (p < b.length) {
    const kind = b[p++];
    if (kind === 0x3b) break;
    if (kind === 0x21) {
      const label = b[p++];
      if (label === 0xf9 && b[p] >= 4) {
        const flags = b[p + 1];
        gce = { disposal: (flags >> 2) & 7, delay: (b[p + 2] | (b[p + 3] << 8)) * 10, transparent: flags & 1 ? b[p + 4] : -1 };
      }
      blocks();
      continue;
    }
    if (kind !== 0x2c) break; // not a GIF block: what came so far
    const fx = b[p] | (b[p + 1] << 8), fy = b[p + 2] | (b[p + 3] << 8), fw = b[p + 4] | (b[p + 5] << 8), fh = b[p + 6] | (b[p + 7] << 8);
    const flags = b[p + 8];
    p += 9;
    const lct = b.subarray(p, p + table(flags));
    p += lct.length;
    const palette = lct.length ? lct : gct;
    const minSize = b[p++];
    const idx = lzw(minSize, blocks(), fw * fh);
    if ((frames.length + 1) * W * H > budget) return null;
    const before = gce.disposal === 3 ? screen.slice() : null;
    // Interlaced: rows come in four passes.
    const rows = [];
    if (flags & 0x40) { for (const [start, step] of [[0, 8], [4, 8], [2, 4], [1, 2]]) for (let y = start; y < fh; y += step) rows.push(y); }
    for (let r = 0; r < fh; r++) {
      const y = fy + (rows.length ? rows[r] : r);
      if (y >= H) continue;
      for (let x = 0; x < fw; x++) {
        const c = idx[r * fw + x];
        if (c === gce.transparent || fx + x >= W || 3 * c + 2 >= palette.length) continue;
        const o = (y * W + fx + x) * 4;
        screen[o] = palette[3 * c]; screen[o + 1] = palette[3 * c + 1]; screen[o + 2] = palette[3 * c + 2]; screen[o + 3] = 255;
      }
    }
    // Like browsers: a delay of 0 or 10 ms plays at 100 ms.
    frames.push({ data: screen.slice(), delay: gce.delay <= 10 ? 100 : gce.delay });
    if (gce.disposal === 2) {
      for (let y = fy; y < Math.min(H, fy + fh); y++) screen.fill(0, (y * W + fx) * 4, (y * W + Math.min(W, fx + fw)) * 4);
    } else if (before) screen.set(before);
    gce = { delay: 0, transparent: -1, disposal: 0 };
  }
  return frames.length > 1 ? { W, H, frames } : null;
}

/** GIF's LZW: the color indices of `count` pixels. */
function lzw(minSize, data, count) {
  const out = new Uint8Array(count);
  const clear = 1 << minSize, eoi = clear + 1;
  const prefix = new Uint16Array(4096), suffix = new Uint8Array(4096), stack = new Uint8Array(4097);
  for (let c = 0; c < clear; c++) suffix[c] = c;
  let size = minSize + 1, mask = (1 << size) - 1, next = eoi + 1;
  let old = -1, first = 0, op = 0, bits = 0, datum = 0, i = 0;
  while (op < count) {
    while (bits < size) { if (i >= data.length) return out; datum |= data[i++] << bits; bits += 8; }
    let code = datum & mask;
    datum >>>= size; bits -= size;
    if (code === clear) { size = minSize + 1; mask = (1 << size) - 1; next = eoi + 1; old = -1; continue; }
    if (code === eoi) break;
    if (old === -1) { if (code >= clear) break; out[op++] = suffix[code]; old = first = code; continue; }
    const cur = code;
    let sp = 0;
    if (code >= next) { stack[sp++] = first; code = old; }
    while (code > eoi) { stack[sp++] = suffix[code]; code = prefix[code]; }
    first = suffix[code];
    stack[sp++] = first;
    if (next < 4096) {
      prefix[next] = old; suffix[next] = first; next++;
      if ((next & mask) === 0 && next < 4096) { size++; mask = (1 << size) - 1; }
    }
    old = cur;
    while (sp > 0 && op < count) out[op++] = stack[--sp];
  }
  return out;
}

// ---------- the tab: a folder, a list of images, or an image ----------

const viewers = new Map(); // tab id → Viewer

class Viewer {
  constructor(ctx) {
    this.ctx = ctx;
    this.g = ctx.canvas.getContext("2d");
    this.img = null;          // what paw.images.load gave
    this.anim = null;         // { frames: [{ bitmap, delay }], i, timer }
    this.fit = true;
    this.s = 1; this.ox = 0; this.oy = 0;
    this.error = ""; this.loading = "";
    this.list = null; this.index = -1;
    this.browser = null;      // a Browser: a folder's files, or a list's images
    this.back = []; this.fwd = []; // folders, for ⌘[ and ⌘]
    this.seq = 0;
    this.shown = true;
    this.resize(ctx);
    ctx.on("resize", (s) => this.resize(s));
    ctx.on("visible", (shown) => { this.shown = shown; if (shown) { this.play(); this.refresh(); } });
    ctx.on("input", ({ text, paths }) => this.openAll(paths && paths.length ? paths : urlsIn(text) || [text]));
    ctx.on("drop", ({ paths }) => paths && paths.length && this.openAll(paths));
    // Paw's /open: { source } an image, { folder }, or { list } of web images.
    ctx.on("open", (w) => (w.folder ? this.openFolder(w.folder) : w.list ? this.showSet(fromList(w.list)) : this.open(w.source)));
    ctx.on("action", ({ id }) => this.act(id));
    ctx.on("zoom", ({ dir }) => this.act(dir > 0 ? "in" : dir < 0 ? "out" : "fit"));
    ctx.on("key", (k) => this.key(k));
    ctx.on("pointer", (e) => this.pointer(e));
    ctx.on("wheel", (e) => this.wheel(e));
    ctx.on("gesture", (e) => this.gesture(e));
    ctx.on("close", () => { this.release(); if (this.browser) this.browser.release(); viewers.delete(ctx.tab); });
    ctx.setPlaceholder(t("A path or URL: a folder, an image or any file… (or drop one here)"));
    ctx.setTitle(t("File Browser"));
    viewers.set(ctx.tab, this);
    this.chrome();
    this.draw();
    prefsReady.then(() => this.start(ctx.state || {}));
  }

  start(state) {
    if (Array.isArray(state.list) && state.list.length) {
      // A list of images: back as it was, the image it showed too.
      this.browser = new Browser(this, fromList(state.list));
      if (state.source) this.open(state.source); else this.showSet(this.browser.set);
    } else if (state.source) this.open(state.source);
    else this.openFolder(state.folder || "."); // a new tab: its folder
  }

  /** The browser while it's what the tab shows. */
  get b2() { return this.browser && this.browser.on ? this.browser : null; }
  /** The folder shown, or the image's. */
  get here() { return (this.browser && this.browser.set.folder) || (this.img && this.img.path && dirname(this.img.path)) || ""; }

  /** A typed or dropped path: relative to the folder shown. */
  resolve(source) {
    source = String(source || "").trim();
    if (!source || isUrl(source) || /^(\/|~|file:)/.test(source) || !this.here) return source;
    return `${this.here.replace(/\/+$/, "")}/${source}`;
  }

  /** One source: a folder, an image or a file for its app; several: their pictures. */
  openAll(sources) {
    sources = sources.map((x) => this.resolve(x)).filter(Boolean);
    if (sources.length > 1) return this.showSet(fromList(sources));
    if (sources.length) this.openAny(sources[0]);
  }

  async openAny(source) {
    if (isUrl(source)) return this.open(source);
    const seq = ++this.seq;
    const l = await paw.files.list(source, { tab: this.ctx.tab, hidden: prefs.hidden }).catch(() => null);
    if (seq !== this.seq) return;
    if (l) return this.showSet(fromListing(l));
    this.open(source); // an image; anything else, its app
  }

  resize({ width, height, dpr }) {
    this.w = width; this.h = height; this.dpr = dpr || 1;
    this.ctx.canvas.width = Math.max(1, Math.round(width * this.dpr));
    this.ctx.canvas.height = Math.max(1, Math.round(height * this.dpr));
    if (this.b2) { this.b2.layout(); this.draw(); return; }
    if (this.fit) this.fitIn(); else this.clamp();
    if (this.img && this.fit) this.chrome(); // the zoom it fits at changed
    this.draw();
  }

  release() {
    clearTimeout(this.anim && this.anim.timer);
    if (this.anim) for (const f of this.anim.frames) f.bitmap.close();
    if (this.img && this.img.bitmap) this.img.bitmap.close();
    this.anim = null; this.img = null;
  }

  /** A file outside the tab: a text file in the terminal's editor, anything else in its app. */
  /** Resolves to what the status says now, or null when it couldn't
   *  (`quiet`: without saying so). */
  async openOutside(path, quiet) {
    const name = nameOf(path);
    try {
      const kind = await paw.files.open(path, { tab: this.ctx.tab });
      const msg = kind === "text" ? t("{name} is open in your editor", { name }) : t("{name} is open in its app", { name });
      this.ctx.setStatus(msg);
      return msg;
    } catch (e) {
      if (!quiet) this.ctx.setStatus(`${t("Couldn't open {source}", { source: name })}: ${e.message}`);
      return null;
    }
  }

  // ---------- an image ----------
  async open(source) {
    source = String(source || "").trim();
    if (!source) return;
    const seq = ++this.seq;
    const was = this.b2; // shown again if this turns out to be a file for its app
    this.error = "";
    this.loading = source;
    if (this.browser) this.browser.on = false;
    this.ctx.setStatus(t("Loading {name}…", { name: nameOf(source) }));
    this.draw();
    let img;
    try {
      img = await paw.images.load(source, { tab: this.ctx.tab });
    } catch (e) {
      if (seq !== this.seq) return;
      this.loading = "";
      // Not an image (or too big for one): its app, and the folder stays.
      const msg = !isUrl(source) && (await this.openOutside(source, true));
      if (seq !== this.seq) return;
      if (msg) {
        if (was) { was.on = true; was.chrome(); } else this.chrome();
        this.ctx.setStatus(msg);
        this.draw();
        return;
      }
      this.release();
      this.list = null;
      this.error = `${t("Couldn't open {source}", { source })}\n${e.message}`;
      this.ctx.setStatus("");
      this.chrome();
      this.draw();
      return;
    }
    if (seq !== this.seq) { img.bitmap.close(); return; }
    this.release();
    this.loading = "";
    this.img = img;
    this.fit = true;
    this.fitIn();
    this.ctx.setTitle(img.name);
    this.source = source;
    // The browser stays, for Esc, while the image is one of it.
    const b = this.browser;
    const ofList = !!(b && !b.set.folder && b.index(source) >= 0);
    const ofFolder = !!(b && b.set.folder && img.path && dirname(img.path) === b.set.folder);
    if (b && !ofList && !ofFolder) { b.release(); this.browser = null; }
    this.ctx.setState(ofList ? { source, list: b.set.items.map((it) => it.source) } : { source: img.path || img.url });
    if (img.mime === "image/gif") this.animate(img, seq);
    img.bytes = null;
    // ← and →: the images of the list or folder shown, in its order; else the folder's.
    if (ofList || ofFolder) {
      const all = b.images();
      const at = ofList ? source : img.path;
      this.list = all.length > 1 ? all : null;
      this.index = all.indexOf(at);
      b.selectSource(at);
      this.chrome();
      this.draw();
      return;
    }
    this.chrome();
    this.draw();
    if (img.path) {
      const list = await paw.images.nearby(img.path).catch(() => []);
      if (seq !== this.seq) return;
      this.list = list.length > 1 ? list : null;
      this.index = this.list ? this.list.indexOf(img.path) : -1;
      this.chrome();
    } else { this.list = null; this.index = -1; }
  }

  // ---------- folders ----------
  /** A folder's files; `select`: the one to start at; `how`: "go" (back
   *  remembers where it was), "back", "fwd" or "reload". */
  async openFolder(path, select, how = "go") {
    const seq = ++this.seq;
    this.error = "";
    this.loading = path;
    this.ctx.setStatus(t("Loading {name}…", { name: nameOf(path) || path }));
    this.draw();
    let l;
    try { l = await paw.files.list(path, { tab: this.ctx.tab, hidden: prefs.hidden }); } catch (e) {
      if (seq !== this.seq) return;
      this.loading = "";
      if (this.browser) this.browser.on = false;
      this.release();
      this.error = `${t("Couldn't open {source}", { source: path })}\n${e.message}`;
      this.ctx.setStatus("");
      this.chrome();
      this.draw();
      return;
    }
    if (seq !== this.seq) return;
    this.loading = "";
    this.showSet(fromListing(l), select, how);
  }

  /** A folder's files (fromListing) or a list's images (fromList). */
  showSet(set, select, how = "go") {
    ++this.seq;
    this.release();
    this.error = "";
    this.loading = "";
    const prev = this.browser && this.browser.set.folder;
    if (set.folder && prev && prev !== set.folder) {
      if (how === "back") this.fwd.push(prev);
      else if (how === "fwd") this.back.push(prev);
      else if (how === "go") { this.back.push(prev); this.fwd = []; }
      if (this.back.length > 100) this.back.shift();
    }
    if (!this.browser || this.browser.set.key !== set.key) {
      if (this.browser) this.browser.release();
      this.browser = new Browser(this, set);
    } else this.browser.update(set);
    const b = this.browser;
    b.on = true;
    if (set.folder) this.listedAt = Date.now();
    b.layout();
    if (select && b.index(select) >= 0) b.selectSource(select, true);
    else b.reveal(b.sel);
    this.ctx.setTitle(set.name);
    this.ctx.setState(set.folder ? { folder: set.folder } : { list: set.items.map((it) => it.source) });
    this.chrome();
    this.draw();
  }

  /** The folder shown again, listed afresh (when the tab is shown again). */
  refresh() {
    const b = this.b2;
    if (!b || !b.set.folder || this.loading || Date.now() - (this.listedAt || 0) < 2000) return;
    this.openFolder(b.set.folder, b.selected(), "reload");
  }

  up() {
    const b = this.browser;
    if (b && b.on && b.set.parent) this.openFolder(b.set.parent, b.set.folder);
  }
  goBack() { if (this.back.length) this.openFolder(this.back.pop(), this.here, "back"); }
  goForward() { if (this.fwd.length) this.openFolder(this.fwd.pop(), null, "fwd"); }

  /** From an image to its folder or list (Esc, Backspace, the button). */
  toBrowser() {
    if (this.b2) return;
    const path = this.img && this.img.path;
    const b = this.browser;
    if (b && !b.set.folder) return this.showSet(b.set, this.source);
    if (b && (!path || dirname(path) === b.set.folder)) return this.openFolder(b.set.folder, path, "reload");
    if (path) return this.openFolder(dirname(path), path);
    if (b) return this.openFolder(b.set.folder, null, "reload");
  }

  async animate(img, seq) {
    let gif = null;
    try { gif = gifFrames(img.bytes); } catch (e) { console.warn("file-browser: GIF frames", e); }
    if (!gif || seq !== this.seq) return;
    const frames = [];
    for (const f of gif.frames) frames.push({ bitmap: await createImageBitmap(new ImageData(f.data, gif.W, gif.H)), delay: f.delay });
    if (seq !== this.seq) { for (const f of frames) f.bitmap.close(); return; }
    this.anim = { frames, i: 0, timer: 0 };
    this.chrome();
    this.play();
  }

  play() {
    const a = this.anim;
    if (!a || a.timer) return;
    const tick = () => {
      a.timer = 0;
      if (this.anim !== a || !this.shown) return;
      a.i = (a.i + 1) % a.frames.length;
      this.draw();
      a.timer = setTimeout(tick, a.frames[a.i].delay);
    };
    a.timer = setTimeout(tick, a.frames[a.i].delay);
  }

  // ---------- zoom and position ----------
  get iw() { return this.img ? this.img.width : 0; }
  get ih() { return this.img ? this.img.height : 0; }
  fitScale() {
    if (!this.img) return 1;
    const pad = 16;
    const k = Math.min((this.w - pad) / this.iw, (this.h - pad) / this.ih);
    // Pictures aren't blown up past their size to fit; drawings (SVG) are.
    return Math.max(0.001, this.img.mime === "image/svg+xml" ? k : Math.min(1, k));
  }
  fitIn() {
    this.s = this.fitScale();
    this.ox = (this.w - this.iw * this.s) / 2;
    this.oy = (this.h - this.ih * this.s) / 2;
  }
  clamp() {
    const dw = this.iw * this.s, dh = this.ih * this.s;
    this.ox = dw <= this.w ? (this.w - dw) / 2 : Math.min(0, Math.max(this.w - dw, this.ox));
    this.oy = dh <= this.h ? (this.h - dh) / 2 : Math.min(0, Math.max(this.h - dh, this.oy));
  }
  zoomTo(s, x = this.w / 2, y = this.h / 2) {
    if (!this.img) return;
    s = Math.min(MAX_SCALE, Math.max(Math.min(this.fitScale(), 0.05), s));
    const ix = (x - this.ox) / this.s, iy = (y - this.oy) / this.s;
    this.s = s;
    this.ox = x - ix * s;
    this.oy = y - iy * s;
    this.fit = false;
    this.clamp();
    this.chrome();
    this.draw();
  }

  act(id) {
    if (id === "folder") return this.toBrowser();
    if (this.b2) return this.b2.act(id);
    if (id === "prev" || id === "next") return this.step(id === "next" ? 1 : -1);
    if (!this.img) return;
    if (id === "fit") { this.fit = true; this.fitIn(); this.chrome(); this.draw(); }
    else if (id === "actual") this.zoomTo(1);
    else if (id === "in") this.zoomTo(this.s * STEP);
    else if (id === "out") this.zoomTo(this.s / STEP);
  }

  step(d) {
    if (!this.list) return;
    this.index = (this.index + d + this.list.length) % this.list.length;
    this.open(this.list[this.index]);
  }

  key(k) {
    if (this.b2) return this.b2.key(k);
    const { key, mod } = k;
    if (key === "Escape" || key === "Backspace" || (mod && key === "ArrowUp")) return this.toBrowser();
    const a = { "+": "in", "=": "in", "-": "out", "_": "out", "0": "fit", "1": "actual", ArrowLeft: "prev", ArrowRight: "next", PageUp: "prev", PageDown: "next" }[key];
    if (a && !mod) this.act(a);
  }

  pointer(e) {
    if (this.b2) return this.b2.pointer(e);
    if (e.type === "dblclick") {
      if (!this.img) return;
      if (this.fit || Math.abs(this.s - 1) > 1e-6) this.zoomTo(1, e.x, e.y); else this.act("fit");
      return;
    }
    if (e.type === "pointerdown" && e.button === 0) {
      this.drag = { x: e.x, y: e.y, ox: this.ox, oy: this.oy };
    } else if (e.type === "pointermove" && this.drag && e.buttons & 1) {
      if (!this.img) return;
      this.ox = this.drag.ox + e.x - this.drag.x;
      this.oy = this.drag.oy + e.y - this.drag.y;
      this.clamp();
      this.draw();
    } else if (e.type === "pointerup") this.drag = null;
  }

  wheel(e) {
    if (this.b2) return this.b2.wheel(e);
    if (!this.img) return;
    if (e.ctrl || e.meta) {
      // A pinch on a trackpad (outside WebKit) or ⌘/⌃ and the wheel: zoom where the pointer is.
      this.zoomTo(this.s * Math.exp(-e.dy * 0.01), e.x, e.y);
      return;
    }
    this.ox -= e.dx;
    this.oy -= e.dy;
    this.clamp();
    this.draw();
  }

  gesture(e) {
    if (this.b2) return this.b2.gesture(e);
    if (!this.img) return;
    if (e.type === "start") this.pinch = this.s;
    else if (e.type === "change" && this.pinch) this.zoomTo(this.pinch * e.scale, e.x, e.y);
    else this.pinch = 0;
  }

  // ---------- the head: status and buttons ----------
  chrome() {
    if (this.b2) return this.b2.chrome();
    const img = this.img;
    if (img) {
      const parts = [`${img.width} × ${img.height}`, TYPE[img.mime] || img.mime, fmtSize(img.size)];
      if (this.anim) parts.push(t("{n} frames", { n: this.anim.frames.length }));
      if (this.list) parts.push(`${this.index + 1}/${this.list.length}`);
      parts.push(`${Math.round(this.s * 100)} %`);
      this.ctx.setStatus(parts.join(" · "));
    } else if (!this.loading) this.ctx.setStatus("");
    const actions = [];
    if (this.browser && !this.browser.set.folder) actions.push({ id: "folder", label: t("{n} images", { n: this.browser.n }), title: t("Back to the images (Esc)") });
    else if ((img && img.path) || this.browser) actions.push({ id: "folder", label: nameOf(this.here) || t("Folder"), title: t("Back to the folder (Esc)") });
    if (this.list) actions.push({ id: "prev", label: "‹", title: t("Previous image in the folder (←)") }, { id: "next", label: "›", title: t("Next image in the folder (→)") });
    if (img) {
      const actual = !this.fit && Math.abs(this.s - 1) < 1e-6;
      actions.push(
        { id: "out", label: "−", title: t("Zoom out (−)") },
        { id: "fit", label: t("Fit"), title: t("Fit in the view (0)"), on: this.fit },
        { id: "actual", label: "100 %", title: t("Actual size (1)"), on: actual },
        { id: "in", label: "+", title: t("Zoom in (+)") },
      );
    }
    this.ctx.setActions(actions);
    this.ctx.setCursor(img ? "grab" : this.loading ? "progress" : "default");
  }

  // ---------- drawing ----------
  draw() {
    const { g, w, h, dpr } = this;
    const theme = this.ctx.theme || {};
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    if (this.b2) return this.b2.paint(g, theme); // while another folder loads, too
    const bitmap = this.anim ? this.anim.frames[this.anim.i].bitmap : this.img && this.img.bitmap;
    if (bitmap) {
      const dw = this.iw * this.s, dh = this.ih * this.s;
      // A checkerboard under it shows where it's transparent.
      g.save();
      g.beginPath();
      g.rect(this.ox, this.oy, dw, dh);
      g.clip();
      g.fillStyle = this.checker(theme);
      g.fillRect(this.ox, this.oy, dw, dh);
      g.restore();
      // Big enough to see the pixels: show them sharp.
      g.imageSmoothingEnabled = this.s < 3;
      g.imageSmoothingQuality = "high";
      g.drawImage(bitmap, this.ox, this.oy, dw, dh);
      return;
    }
    // Nothing to show yet: that it's loading, or what went wrong.
    const text = this.error ? this.error.split("\n")
      : this.loading ? [t("Loading {name}…", { name: nameOf(this.loading) || this.loading })]
      : [t("Type a path or URL below, or drop a file here.")];
    const dim = theme.dim || "#8b8f98";
    const rows = [];
    text.forEach((line, i) => {
      const font = `${i === 0 && this.error ? 600 : 400} ${i === 0 ? 14 : 12.5}px -apple-system, system-ui, sans-serif`;
      g.font = font;
      for (const l of wrap(g, line, Math.max(80, w - 48))) rows.push({ l, font, color: i === 0 && this.error ? "#e5534b" : dim });
    });
    g.textAlign = "center";
    g.textBaseline = "middle";
    const lh = 20;
    rows.forEach((r, i) => {
      g.font = r.font;
      g.fillStyle = r.color;
      g.fillText(r.l, w / 2, h / 2 + (i - (rows.length - 1) / 2) * lh);
    });
  }

  checker(theme) {
    if (this.pattern) return this.pattern;
    const c = new OffscreenCanvas(16, 16);
    const x = c.getContext("2d");
    x.fillStyle = theme.dark ? "#2a2a2e" : "#ffffff";
    x.fillRect(0, 0, 16, 16);
    x.fillStyle = theme.dark ? "#36363b" : "#e9e9ec";
    x.fillRect(0, 0, 8, 8);
    x.fillRect(8, 8, 8, 8);
    return (this.pattern = this.g.createPattern(c, "repeat"));
  }
}

const dirname = (p) => p.replace(/\/[^/]*$/, "") || "/";
const isUrl = (x) => /^https?:\/\//i.test(x);
/** What a source is shown as: its file name. */
function nameOf(source) {
  const s = String(source).replace(/[?#].*$/, "").replace(/\/+$/, "");
  const last = s.slice(s.lastIndexOf("/") + 1) || s;
  try { return decodeURIComponent(last); } catch (e) { return last; }
}
/** Several URLs in typed text (one per word), or null. */
function urlsIn(text) {
  const words = String(text || "").trim().split(/\s+/).filter(Boolean);
  return words.length > 1 && words.every(isUrl) ? words : null;
}

// What the browser shows: { key, name, folder (its path, or null for a list),
// parent, truncated, items: [{ source (a path or URL), name, kind ("folder" |
// "file"), image, size, modified, hidden, i0 (its place by name) }] }.
const fromListing = (l) => ({
  key: `folder:${l.path}`, name: l.name, folder: l.path, parent: l.parent || null, truncated: !!l.truncated,
  items: l.entries.map((e, i0) => ({ source: e.path, name: e.name, kind: e.kind, image: !!e.image, size: e.kind === "file" ? e.size : null, modified: e.modified || 0, hidden: !!e.hidden, i0 })),
});
const MAX_LIST = 1000;
function fromList(sources) {
  const seen = new Set();
  const list = sources.map(String).filter((x) => x && !seen.has(x) && seen.add(x)).slice(0, MAX_LIST);
  return { key: `list:${list.join("\n")}`, name: list.length === 1 ? t("1 image") : t("{n} images", { n: list.length }), folder: null, parent: null, truncated: false,
    items: list.map((x, i0) => ({ source: x, name: nameOf(x), kind: "file", image: true, size: null, modified: 0, hidden: false, i0 })) };
}

// ---------- the browser: a folder's files as icons, pictures as thumbnails ----------
const THUMBS_AT_ONCE = 4;
const THUMBS_KEPT = 400; // bitmaps; the ones furthest from the view go first

class Browser {
  constructor(viewer, set) {
    this.v = viewer;
    this.set = set;
    this.on = false;
    this.sel = 0;
    this.y = 0;               // how far it's scrolled
    this.hover = -1;
    this.hoverCrumb = -1;
    this.crumbs = [];         // the path bar's folders, where they're drawn
    this.thumbs = new Map();  // source → { bitmap, px } | { failed: true }
    this.wanted = new Set();  // sources waiting for a thumbnail, or loading
    this.running = 0;
    this.gen = 0;             // thumbnails asked for before a release are dropped
    this.typed = ""; this.typedAt = 0;
    this.sortItems();
  }
  get n() { return this.set.items.length; }
  get tile() { return prefs.tile; }
  selected() { const it = this.set.items[this.sel]; return it ? it.source : null; }
  /** Folders first, then by the chosen order (by name: as listed). */
  sortItems() {
    const by = { date: (a, b) => b.modified - a.modified, size: (a, b) => (b.size || 0) - (a.size || 0) }[prefs.sort];
    this.set.items.sort((a, b) => (a.kind !== "folder") - (b.kind !== "folder") || (by ? by(a, b) : 0) || a.i0 - b.i0);
    this.byPath = null;
  }
  /** The folder listed again: its files, the selected one kept. */
  update(set) {
    const at = this.selected();
    this.set = set;
    this.sortItems();
    const i = at ? this.index(at) : -1;
    this.sel = i >= 0 ? i : Math.min(this.sel, Math.max(0, this.n - 1));
  }
  /** Its images, in the order shown (for ← and → in the viewer). */
  images() { return this.set.items.filter((it) => it.image).map((it) => it.source); }

  release() {
    this.gen++;
    for (const th of this.thumbs.values()) if (th.bitmap) th.bitmap.close();
    this.thumbs.clear();
    this.wanted.clear();
  }

  // ---------- the grid ----------
  layout() {
    const { w } = this.v;
    const cw = this.tile + TILE.gap;
    this.cols = Math.max(1, Math.floor((w - 2 * TILE.pad + TILE.gap) / cw));
    this.rowH = this.tile + TILE.label + TILE.gap;
    this.x0 = Math.max(TILE.pad, (w - (this.cols * cw - TILE.gap)) / 2);
    this.rows = Math.ceil(this.n / this.cols);
    this.clampY();
  }
  get viewH() { return Math.max(0, this.v.h - BAR); }
  get contentH() { return 2 * TILE.pad + this.rows * this.rowH - TILE.gap; }
  clampY() { this.y = Math.max(0, Math.min(this.y, this.contentH - this.viewH)); }
  cell(i) {
    const r = Math.floor(i / this.cols), c = i % this.cols;
    return { x: this.x0 + c * (this.tile + TILE.gap), y: BAR + TILE.pad + r * this.rowH - this.y };
  }
  at(x, y) {
    if (y < BAR) return -1;
    const c = Math.floor((x - this.x0) / (this.tile + TILE.gap));
    const r = Math.floor((y - BAR + this.y - TILE.pad) / this.rowH);
    if (c < 0 || c >= this.cols || r < 0) return -1;
    const i = r * this.cols + c;
    const p = this.cell(i);
    return i < this.n && x <= p.x + this.tile && y <= p.y + this.tile + TILE.label ? i : -1;
  }
  /** Scroll so item i is in view (centred when `center`). */
  reveal(i, center) {
    if (!this.n) return;
    const top = TILE.pad + Math.floor(i / this.cols) * this.rowH;
    if (center) this.y = top - (this.viewH - this.rowH) / 2;
    else if (top < this.y + TILE.pad) this.y = top - TILE.pad;
    else if (top + this.rowH > this.y + this.viewH) this.y = top + this.rowH - this.viewH + TILE.pad;
    this.clampY();
  }
  /** Bigger or smaller icons. */
  resizeTiles(tile, x, y) {
    tile = Math.round(Math.min(TILE.max, Math.max(TILE.min, tile)));
    if (tile === this.tile) return;
    // The item under the pointer (or the selected one) stays where it is.
    const i = x == null ? this.sel : Math.max(0, this.at(x, y));
    const before = this.cell(i).y;
    prefs.tile = tile;
    savePrefs();
    this.layout();
    this.y += this.cell(i).y - before;
    this.clampY();
    this.chrome();
    this.draw();
  }

  // ---------- input ----------
  act(id) {
    if (id === "in") return this.resizeTiles(this.tile * STEP);
    if (id === "out") return this.resizeTiles(this.tile / STEP);
    if (id === "fit") return this.resizeTiles(TILE.start);
    if (id === "back") return this.v.goBack();
    if (id === "fwd") return this.v.goForward();
    if (id === "up") return this.v.up();
    if (id === "reveal" && this.set.folder) return this.v.openOutside(this.set.folder);
    if (id === "sort") {
      prefs.sort = { name: "date", date: "size", size: "name" }[prefs.sort] || "name";
      savePrefs();
      const at = this.selected();
      this.sortItems();
      if (at) this.sel = Math.max(0, this.index(at));
      this.layout();
      this.reveal(this.sel, true);
      this.chrome();
      this.draw();
      return;
    }
    if (id === "hidden") {
      prefs.hidden = !prefs.hidden;
      savePrefs();
      if (this.set.folder) this.v.openFolder(this.set.folder, this.selected(), "reload");
    }
  }
  select(i) {
    if (!this.n) return;
    this.sel = Math.max(0, Math.min(this.n - 1, i));
    this.reveal(this.sel);
    this.chrome();
    this.draw();
  }
  selectSource(source, center) {
    const i = this.index(source);
    if (i < 0) return;
    this.sel = i;
    if (this.cols) this.reveal(i, center);
  }
  /** Double-click, Return: a folder goes in (an app opens), an image shows
   *  here, anything else opens outside (text in the editor). */
  openItem(i) {
    const it = this.set.items[i];
    if (!it) return;
    this.sel = i;
    if (it.kind === "folder") return /\.app$/i.test(it.name) ? this.v.openOutside(it.source) : this.v.openFolder(it.source);
    if (it.image) return this.v.open(it.source);
    this.v.openOutside(it.source);
  }
  key({ key, alt, mod }) {
    if (key === "Backspace" || ((mod || alt) && key === "ArrowUp")) return this.v.up();
    if ((mod && key === "[") || (alt && key === "ArrowLeft")) return this.v.goBack();
    if ((mod && key === "]") || (alt && key === "ArrowRight")) return this.v.goForward();
    if (mod && key === "ArrowDown") return this.openItem(this.sel);
    if (mod) return;
    const page = Math.max(1, Math.floor(this.viewH / this.rowH)) * this.cols;
    const moves = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -this.cols, ArrowDown: this.cols, PageUp: -page, PageDown: page };
    if (key in moves) return this.select(this.sel + moves[key]);
    if (key === "Home") return this.select(0);
    if (key === "End") return this.select(this.n - 1);
    if (key === "Enter" || key === " ") return this.openItem(this.sel);
    const a = { "+": "in", "=": "in", "-": "out", "_": "out" }[key];
    if (a) return this.act(a);
    if (key.length === 1 && !alt) this.jump(key);
  }
  /** A name's first letters, typed quickly: the first item they start. */
  jump(ch) {
    const now = Date.now();
    this.typed = now - this.typedAt < 900 ? this.typed + ch.toLowerCase() : ch.toLowerCase();
    this.typedAt = now;
    const i = this.set.items.findIndex((it) => it.name.toLowerCase().startsWith(this.typed));
    if (i >= 0) this.select(i);
  }
  crumbAt(x, y) { return y < BAR ? this.crumbs.find((c) => x >= c.x0 && x <= c.x1) || null : null; }
  pointer(e) {
    if (e.type === "pointermove" || e.type === "pointerleave") {
      const out = e.type === "pointerleave";
      const i = out ? -1 : this.at(e.x, e.y);
      const c = out ? null : this.crumbAt(e.x, e.y);
      const ci = c ? c.i : -1;
      if (i !== this.hover || ci !== this.hoverCrumb) {
        this.hover = i;
        this.hoverCrumb = ci;
        this.v.ctx.setCursor(i >= 0 || c ? "pointer" : "default");
        this.draw();
      }
    } else if (e.type === "pointerdown" && e.button === 0) {
      this.down = this.at(e.x, e.y);
      this.downCrumb = this.crumbAt(e.x, e.y);
    } else if (e.type === "pointerup") {
      const c = this.crumbAt(e.x, e.y);
      if (c && this.downCrumb && c.path === this.downCrumb.path) { this.downCrumb = null; return this.v.openFolder(c.path, this.set.folder); }
      const i = this.at(e.x, e.y);
      if (i >= 0 && i === this.down) this.select(i);
      this.down = -1;
    } else if (e.type === "dblclick") {
      const i = this.at(e.x, e.y);
      if (i >= 0) this.openItem(i);
    }
  }
  wheel(e) {
    if (e.ctrl || e.meta) return this.resizeTiles(this.tile * Math.exp(-e.dy * 0.01), e.x, e.y);
    this.y += e.dy;
    this.clampY();
    this.hover = this.at(e.x, e.y);
    this.draw();
  }
  gesture(e) {
    if (e.type === "start") this.pinch = this.tile;
    else if (e.type === "change" && this.pinch) this.resizeTiles(this.pinch * e.scale, e.x, e.y);
    else this.pinch = 0;
  }

  // ---------- the head ----------
  chrome() {
    const it = this.set.items[this.sel];
    const folder = !!this.set.folder;
    const count = folder ? (this.n === 1 ? t("1 item") : t("{n} items", { n: this.n })) : (this.n === 1 ? t("1 image") : t("{n} images", { n: this.n }));
    const parts = it ? [`${this.sel + 1}/${this.n}`, it.name, it.kind === "folder" ? t("Folder") : it.size != null ? fmtSize(it.size) : "", it.modified ? fmtDate(it.modified) : ""] : [count];
    if (this.set.truncated) parts.push(t("the first {n} shown", { n: this.n }));
    if (!this.v.loading) this.v.ctx.setStatus(parts.filter(Boolean).join(" · "));
    const sortLabel = { name: t("Name"), date: t("Date"), size: t("Size") }[prefs.sort];
    const actions = [];
    if (folder) {
      actions.push(
        { id: "back", label: "‹", title: t("Back ({key})", { key: `${MOD}[` }), disabled: !this.v.back.length },
        { id: "fwd", label: "›", title: t("Forward ({key})", { key: `${MOD}]` }), disabled: !this.v.fwd.length },
        { id: "up", label: "↑", title: t("The folder it's in ({key})", { key: `${MOD}↑` }), disabled: !this.set.parent },
        { id: "sort", label: `${sortLabel} ▾`, title: t("Sorted by name, date or size (click to change)") },
        { id: "hidden", label: t("Hidden"), title: t("Show hidden files"), on: prefs.hidden },
      );
    }
    actions.push(
      { id: "out", label: "−", title: t("Smaller icons (−)"), disabled: this.tile <= TILE.min },
      { id: "in", label: "+", title: t("Bigger icons (+)"), disabled: this.tile >= TILE.max },
    );
    if (folder) actions.push({ id: "reveal", label: IS_MAC ? "Finder" : t("Files"), title: IS_MAC ? t("Open this folder in Finder") : t("Open this folder in your file manager") });
    this.v.ctx.setActions(actions);
    this.v.ctx.setCursor(this.hover >= 0 ? "pointer" : "default");
  }

  // ---------- drawing ----------
  draw() { if (this.on) this.v.draw(); }
  paint(g, theme) {
    const { w, h, dpr } = this.v;
    const fg = theme.fg || "#e4e4e7", dim = theme.dim || "#8b8f98", accent = theme.accent || "#7dcfff";
    // The grid, under the path bar.
    g.save();
    g.beginPath();
    g.rect(0, BAR, w, h - BAR);
    g.clip();
    if (!this.n) {
      g.font = "400 13px -apple-system, system-ui, sans-serif";
      g.fillStyle = dim;
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(this.set.folder ? t("This folder is empty") : t("No images"), w / 2, BAR + (h - BAR) / 2);
    }
    const first = Math.max(0, Math.floor((this.y - TILE.pad) / this.rowH) * this.cols);
    const last = Math.min(this.n - 1, Math.ceil((this.y + this.viewH) / this.rowH) * this.cols + this.cols - 1);
    const px = Math.min(1024, Math.ceil((this.tile * dpr) / 64) * 64);
    g.font = "400 11.5px -apple-system, system-ui, sans-serif";
    g.textAlign = "center";
    g.textBaseline = "middle";
    for (let i = first; i <= last; i++) {
      const it = this.set.items[i];
      const { x, y } = this.cell(i);
      const ts = this.tile;
      // The selected one, and the one under the pointer.
      if (i === this.sel || i === this.hover) {
        g.save();
        g.globalAlpha = i === this.sel ? 0.22 : 0.08;
        g.fillStyle = i === this.sel ? accent : fg;
        roundRect(g, x - 5, y - 5, ts + 10, ts + TILE.label + 6, 9);
        g.fill();
        g.restore();
      }
      if (it.hidden) g.globalAlpha = 0.55;
      const th = it.image ? this.thumbs.get(it.source) : null;
      if (th && th.bitmap) {
        const k = Math.min((ts - 6) / th.bitmap.width, (ts - 6) / th.bitmap.height, th.scale);
        const dw = th.bitmap.width * k, dh = th.bitmap.height * k;
        const dx = x + (ts - dw) / 2, dy = y + (ts - dh) / 2;
        g.save();
        g.fillStyle = this.v.checker(theme);
        g.fillRect(dx, dy, dw, dh);
        g.restore();
        g.imageSmoothingEnabled = true;
        g.imageSmoothingQuality = "high";
        g.drawImage(th.bitmap, dx, dy, dw, dh);
        g.strokeStyle = theme.dark ? "rgba(255,255,255,0.12)" : "rgba(0,0,0,0.12)";
        g.lineWidth = 1;
        g.strokeRect(dx + 0.5, dy + 0.5, dw - 1, dh - 1);
      } else drawIcon(g, it, x, y, ts, theme);
      if (it.image && (!th || (th.bitmap && th.px < px * 0.75 && th.px < th.max))) this.want(it.source);
      g.fillStyle = i === this.sel ? fg : dim;
      g.font = `${i === this.sel ? 600 : 400} 11.5px -apple-system, system-ui, sans-serif`;
      g.fillText(ellipsize(g, it.name, ts + 8), x + ts / 2, y + ts + TILE.label / 2 + 2);
      g.globalAlpha = 1;
    }
    this.pump(first, last, px);
    // How far down it is.
    if (this.contentH > this.viewH) {
      const vh = this.viewH;
      const bh = Math.max(24, (vh * vh) / this.contentH);
      const by = BAR + (this.y / (this.contentH - vh)) * (vh - bh);
      g.fillStyle = theme.dark ? "rgba(255,255,255,0.18)" : "rgba(0,0,0,0.18)";
      roundRect(g, w - 6, by + 2, 3, bh - 4, 1.5);
      g.fill();
    }
    g.restore();
    this.paintBar(g, theme, fg, dim, accent);
  }

  /** The path bar: the folder and the ones it's in (clickable), or the list's name. */
  paintBar(g, theme, fg, dim, accent) {
    const { w } = this.v;
    g.fillStyle = theme.dark ? "rgba(255,255,255,0.035)" : "rgba(0,0,0,0.03)";
    g.fillRect(0, 0, w, BAR);
    g.fillStyle = theme.dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)";
    g.fillRect(0, BAR - 1, w, 1);
    g.font = "500 12.5px -apple-system, system-ui, sans-serif";
    g.textAlign = "left";
    g.textBaseline = "middle";
    this.crumbs = [];
    const y = BAR / 2;
    if (!this.set.folder) { g.fillStyle = fg; g.fillText(ellipsize(g, this.set.name, w - 24), 12, y); return; }
    const all = crumbsOf(this.set.folder);
    const sep = "  ›  ", sepW = g.measureText(sep).width, dotsW = g.measureText("…").width;
    const widths = all.map((c) => g.measureText(c.label).width);
    const total = (a) => widths.slice(a).reduce((s, x) => s + x, 0) + (all.length - a - 1) * sepW + (a > 0 ? dotsW + sepW : 0);
    let first = 0;
    while (first < all.length - 1 && total(first) > w - 24) first++;
    let x = 12;
    if (first > 0) { g.fillStyle = dim; g.fillText("…", x, y); x += dotsW; g.fillText(sep, x, y); x += sepW; }
    for (let i = first; i < all.length; i++) {
      const c = all[i], last = i === all.length - 1;
      const label = last ? ellipsize(g, c.label, Math.max(20, w - 12 - x)) : c.label;
      const lw = g.measureText(label).width;
      g.fillStyle = last ? fg : this.hoverCrumb === i ? accent : dim;
      g.fillText(label, x, y);
      if (!last) this.crumbs.push({ i, x0: x - 4, x1: x + lw + 4, path: c.path });
      x += lw;
      if (!last) { g.fillStyle = dim; g.fillText(sep, x, y); x += sepW; }
    }
  }

  // ---------- thumbnails ----------
  want(path) { this.wanted.add(path); }
  /** Load the wanted thumbnails, a few at a time, those in view first. */
  pump(first, last, px) {
    this.view = [first, last, px];
    const gen = this.gen;
    while (this.running < THUMBS_AT_ONCE) {
      const [a, b] = this.view;
      let path = null;
      for (let i = a; i <= b && !path; i++) {
        const p = this.set.items[i].source;
        if (this.wanted.has(p) && !(this.thumbs.get(p) || {}).loading) path = p;
      }
      if (!path) break;
      this.wanted.delete(path);
      const old = this.thumbs.get(path);
      this.thumbs.set(path, { ...(old || {}), loading: true });
      this.running++;
      const want = this.view[2];
      paw.images.load(path, { tab: this.v.ctx.tab, thumb: want })
        .then((img) => {
          if (gen !== this.gen) { img.bitmap.close(); return; }
          // What a list's picture is, now that it's known.
          const it = this.set.items[this.index(path)];
          if (it && it.size == null) { it.size = img.size; if (img.url) it.name = img.name; if (it === this.set.items[this.sel]) this.chrome(); }
          const prev = this.thumbs.get(path);
          if (prev && prev.bitmap) prev.bitmap.close();
          // scale: an SVG drawn bigger than its size isn't shown bigger than it.
          const max = Math.max(img.width, img.height);
          this.thumbs.set(path, { bitmap: img.bitmap, px: want, max, scale: img.mime === "image/svg+xml" ? Infinity : max / Math.max(img.bitmap.width, img.bitmap.height) });
        })
        .catch(() => { if (gen === this.gen) this.thumbs.set(path, { failed: true }); })
        .finally(() => {
          if (gen !== this.gen) return;
          this.running--;
          this.evict();
          this.draw();
        });
    }
    // What's no longer in view needn't load.
    for (const p of this.wanted) {
      const i = this.index(p);
      if (i < this.view[0] || i > this.view[1]) this.wanted.delete(p);
    }
  }
  index(path) {
    this.byPath = this.byPath && this.byPath.items === this.set.items ? this.byPath : { items: this.set.items, map: new Map(this.set.items.map((it, i) => [it.source, i])) };
    const i = this.byPath.map.get(path);
    return i == null ? -1 : i;
  }
  evict() {
    const kept = [...this.thumbs.entries()].filter(([, th]) => th.bitmap);
    if (kept.length <= THUMBS_KEPT) return;
    const mid = (this.view[0] + this.view[1]) / 2;
    kept.sort((a, b) => Math.abs(this.index(b[0]) - mid) - Math.abs(this.index(a[0]) - mid));
    for (const [p, th] of kept.slice(0, kept.length - THUMBS_KEPT)) { th.bitmap.close(); this.thumbs.delete(p); }
  }
}

/** A folder's path as the folders it's in: [{ label, path }], "/" first. */
function crumbsOf(folder) {
  const out = [{ label: "/", path: "/" }];
  let acc = "";
  for (const part of folder.split("/").filter(Boolean)) { acc += `/${part}`; out.push({ label: part, path: acc }); }
  return out;
}

// ---------- icons ----------
// A file's icon: a page with its extension on a band coloured by its kind.
const KINDS = [
  ["#d29922", /^(js|mjs|cjs|ts|tsx|jsx|rs|py|go|c|h|cc|cpp|hpp|m|mm|java|kt|kts|swift|rb|php|sh|zsh|bash|fish|lua|pl|cs|scala|dart|zig|ex|exs|clj|hs|ml|sql|vue|svelte|css|scss|less|html|htm|xml|wasm)$/],
  ["#768390", /^(md|markdown|txt|text|rst|log|csv|tsv|json|jsonl|yaml|yml|toml|ini|conf|cfg|env|lock|plist)$/],
  ["#e5534b", /^pdf$/],
  ["#4c8ed9", /^(doc|docx|odt|rtf|pages|epub)$/],
  ["#3fa66b", /^(xls|xlsx|ods|numbers)$/],
  ["#e0823d", /^(ppt|pptx|odp|key)$/],
  ["#a371f7", /^(mp3|wav|flac|aac|m4a|ogg|opus|aif|aiff|mid|midi)$/],
  ["#db61a2", /^(mp4|mov|mkv|avi|webm|m4v|wmv)$/],
  ["#9c7a55", /^(zip|tar|gz|tgz|bz2|xz|7z|rar|zst|dmg|iso|pkg|deb|rpm|jar)$/],
  ["#2bb5a8", /^(png|jpe?g|jpe|jfif|gif|webp|svg|bmp|ico|icns|avif|tiff?|heic|heif|apng|psd|raw|cr2|nef|dng)$/],
];
const extOf = (name) => { const m = /\.([^./]{1,8})$/.exec(name); return m && m.index > 0 ? m[1].toLowerCase() : ""; };
const kindColor = (ext) => (KINDS.find(([, re]) => re.test(ext)) || ["#8b949e"])[0];

function drawIcon(g, it, x, y, s, theme) {
  const dark = !!theme.dark;
  if (it.kind === "folder") {
    const w = s * 0.78, h = w * 0.68;
    const fx = x + (s - w) / 2, fy = y + (s - h) / 2 + s * 0.05;
    const r = Math.max(2, s * 0.04);
    g.fillStyle = dark ? "#2f6fae" : "#5a9fe0";
    roundRect(g, fx, fy - h * 0.1, w * 0.42, h * 0.3, r);
    g.fill();
    roundRect(g, fx, fy, w, h, r);
    g.fill();
    g.fillStyle = dark ? "#4a90d4" : "#7ab8f2";
    roundRect(g, fx, fy + h * 0.16, w, h * 0.84, r);
    g.fill();
    if (/\.app$/i.test(it.name)) {
      g.fillStyle = "rgba(255,255,255,0.85)";
      g.font = `600 ${Math.max(8, Math.round(s * 0.14))}px -apple-system, system-ui, sans-serif`;
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText("APP", fx + w / 2, fy + h * 0.58);
    }
    return;
  }
  const ph = s * 0.82, pw = ph * 0.76;
  const px = x + (s - pw) / 2, py = y + (s - ph) / 2, fold = pw * 0.3;
  g.beginPath();
  g.moveTo(px, py);
  g.lineTo(px + pw - fold, py);
  g.lineTo(px + pw, py + fold);
  g.lineTo(px + pw, py + ph);
  g.lineTo(px, py + ph);
  g.closePath();
  g.fillStyle = dark ? "#30333a" : "#fbfbfc";
  g.fill();
  g.strokeStyle = dark ? "rgba(255,255,255,0.2)" : "rgba(0,0,0,0.18)";
  g.lineWidth = 1;
  g.stroke();
  g.beginPath();
  g.moveTo(px + pw - fold, py);
  g.lineTo(px + pw - fold, py + fold);
  g.lineTo(px + pw, py + fold);
  g.closePath();
  g.fillStyle = dark ? "#464a53" : "#e2e4e9";
  g.fill();
  g.stroke();
  const ext = extOf(it.name);
  if (!ext) return;
  const label = ext.toUpperCase().slice(0, 4);
  const bh = ph * 0.2;
  g.fillStyle = kindColor(ext);
  roundRect(g, px + pw * 0.1, py + ph * 0.58, pw * 0.8, bh, Math.max(2, bh * 0.2));
  g.fill();
  g.fillStyle = "#ffffff";
  g.font = `700 ${Math.max(7, Math.min(15, Math.round(bh * 0.62)))}px -apple-system, system-ui, sans-serif`;
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(ellipsize(g, label, pw * 0.74), px + pw / 2, py + ph * 0.58 + bh / 2 + 0.5);
}

function roundRect(g, x, y, w, h, r) {
  g.beginPath();
  g.moveTo(x + r, y);
  g.arcTo(x + w, y, x + w, y + h, r);
  g.arcTo(x + w, y + h, x, y + h, r);
  g.arcTo(x, y + h, x, y, r);
  g.arcTo(x, y, x + w, y, r);
  g.closePath();
}

/** Text cut to `max` pixels, with … where it's cut. */
function ellipsize(g, text, max) {
  if (g.measureText(text).width <= max) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (g.measureText(text.slice(0, mid) + "…").width <= max) lo = mid; else hi = mid - 1;
  }
  return text.slice(0, lo) + "…";
}

/** A line broken into lines that fit `max` pixels. */
function wrap(g, text, max) {
  const out = [];
  let line = "";
  for (const word of String(text).split(/(\s+)/)) {
    if (line && g.measureText(line + word).width > max) { out.push(line.trim()); line = word.trimStart(); } else line += word;
  }
  if (line.trim()) out.push(line.trim());
  return out.length ? out : [""];
}

// Paw's /open hands it images (files) and folders (folders).
paw.tab(KEY, { label: t("File Browser"), placeholder: t("A path or URL: a folder, an image or any file… (or drop one here)"), files: ["image/*"], folders: true }, (ctx) => new Viewer(ctx));
