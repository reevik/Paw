// Image Viewer: an image from disk or the web in a tab of its own, or in a
// pane beside another tab (a split). JPEG, PNG, GIF (animated too), WebP,
// SVG, AVIF, BMP, ICO, and on macOS TIFF and HEIC.
//
//   /image <path or URL>           in a new tab
//   /image --right <path or URL>   in a pane on the right (--below: under it)
//   /image                         pick a file
//   /gallery [folder]              a folder's images as a grid (the tab's
//                                  folder when none is given; --right, --below)
//   /gallery <image> <image> …     those images (paths or URLs) as a grid
//
// In the tab: type a path or URL in the prompt, drop a file, or click Open…
// Clicking the preview Paw's own /open shows of an image shows it here too,
// in a pane on the right.
// Zoom with the buttons, + / − / 0 (fit) / 1 (100 %), ⌘+ / ⌘−, a pinch or
// ⌘-scroll; drag or scroll to move around; double-click switches between fit
// and 100 %; ← and → go to the previous and next image in the folder; G or
// Esc shows the folder as a gallery.
//
// In the gallery: click a picture (or pick one with the arrow keys and press
// Return) to see it; + / −, ⌘+ / ⌘−, a pinch or ⌘-scroll make the pictures
// bigger or smaller. A folder typed or dropped in the tab opens as a gallery,
// and so do several files dropped at once, or several URLs typed.
//
// Paw reads the files and downloads the images (the "images" permission)
// and only hands over images; this plugin never touches the network itself.

const KEY = "image";
const T = {
  en: {},
  de: {
    "Image Viewer": "Bildbetrachter",
    "Path or URL of an image… (or drop one here)": "Pfad oder URL eines Bildes… (oder hierher ziehen)",
    "Open…": "Öffnen…",
    "Open an image file (O)": "Eine Bilddatei öffnen (O)",
    "Fit": "Einpassen",
    "Fit in the view (0)": "In die Ansicht einpassen (0)",
    "Actual size (1)": "Originalgröße (1)",
    "Zoom out (−)": "Verkleinern (−)",
    "Zoom in (+)": "Vergrößern (+)",
    "Previous image in the folder (←)": "Vorheriges Bild im Ordner (←)",
    "Next image in the folder (→)": "Nächstes Bild im Ordner (→)",
    "Drop an image here, click to pick one, or type a path or URL below.": "Zieh ein Bild hierher, klick, um eins auszuwählen, oder gib unten einen Pfad oder eine URL ein.",
    "Loading {name}…": "{name} wird geladen…",
    "{n} frames": "{n} Bilder",
    "Couldn't open {source}": "{source} konnte nicht geöffnet werden",
    "Show an image from disk or the web, in a tab of its own (--right or --below: beside this one)": "Ein Bild von der Festplatte oder aus dem Web zeigen, in einem eigenen Tab (--right oder --below: neben diesem)",
    "[--right | --below] <path or URL>": "[--right | --below] <Pfad oder URL>",
    "Path or URL of an image, or a folder… (or drop one here)": "Pfad oder URL eines Bildes oder ein Ordner… (oder hierher ziehen)",
    "Gallery": "Galerie",
    "All the images in this folder (G)": "Alle Bilder in diesem Ordner (G)",
    "Smaller pictures (−)": "Kleinere Bilder (−)",
    "Bigger pictures (+)": "Größere Bilder (+)",
    "{n} images": "{n} Bilder",
    "1 image": "1 Bild",
    "No images in {folder}": "Keine Bilder in {folder}",
    "A gallery: a folder's images (the tab's folder when none is given), or the images, paths or URLs, given (--right or --below: beside this tab)": "Eine Galerie: die Bilder eines Ordners (ohne Angabe der Ordner des Tabs) oder die angegebenen Bilder, Pfade oder URLs (--right oder --below: neben diesem Tab)",
    "[--right | --below] [folder | image…]": "[--right | --below] [Ordner | Bild…]",
    "Back to the gallery (G)": "Zurück zur Galerie (G)",
  },
  tr: {
    "Image Viewer": "Görsel Görüntüleyici",
    "Path or URL of an image… (or drop one here)": "Bir görselin yolu veya URL'si… (ya da buraya bırakın)",
    "Open…": "Aç…",
    "Open an image file (O)": "Bir görsel dosyası aç (O)",
    "Fit": "Sığdır",
    "Fit in the view (0)": "Görünüme sığdır (0)",
    "Actual size (1)": "Gerçek boyut (1)",
    "Zoom out (−)": "Uzaklaştır (−)",
    "Zoom in (+)": "Yakınlaştır (+)",
    "Previous image in the folder (←)": "Klasördeki önceki görsel (←)",
    "Next image in the folder (→)": "Klasördeki sonraki görsel (→)",
    "Drop an image here, click to pick one, or type a path or URL below.": "Buraya bir görsel bırakın, seçmek için tıklayın ya da aşağıya bir yol veya URL yazın.",
    "Loading {name}…": "{name} yükleniyor…",
    "{n} frames": "{n} kare",
    "Couldn't open {source}": "{source} açılamadı",
    "Show an image from disk or the web, in a tab of its own (--right or --below: beside this one)": "Diskten veya web'den bir görseli kendi sekmesinde göster (--right ya da --below: bu sekmenin yanında)",
    "[--right | --below] <path or URL>": "[--right | --below] <yol veya URL>",
    "Path or URL of an image, or a folder… (or drop one here)": "Bir görselin yolu veya URL'si ya da bir klasör… (ya da buraya bırakın)",
    "Gallery": "Galeri",
    "All the images in this folder (G)": "Bu klasördeki tüm görseller (G)",
    "Smaller pictures (−)": "Daha küçük resimler (−)",
    "Bigger pictures (+)": "Daha büyük resimler (+)",
    "{n} images": "{n} görsel",
    "1 image": "1 görsel",
    "No images in {folder}": "{folder} içinde görsel yok",
    "A gallery: a folder's images (the tab's folder when none is given), or the images, paths or URLs, given (--right or --below: beside this tab)": "Bir galeri: bir klasörün görselleri (verilmezse sekmenin klasörü) ya da verilen görseller, yollar veya URL'ler (--right ya da --below: bu sekmenin yanında)",
    "[--right | --below] [folder | image…]": "[--right | --below] [klasör | görsel…]",
    "Back to the gallery (G)": "Galeriye dön (G)",
  },
};
const t = (text, vars) => {
  const s = (T[paw.language] || {})[text] || text;
  return vars ? s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : s;
};

const fmtSize = (n) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(n < 10240 ? 1 : 0)} KB` : `${(n / 1048576).toFixed(1)} MB`);
const TYPE = { "image/png": "PNG", "image/jpeg": "JPEG", "image/gif": "GIF", "image/webp": "WebP", "image/svg+xml": "SVG", "image/avif": "AVIF",
  "image/bmp": "BMP", "image/x-icon": "ICO", "image/tiff": "TIFF", "image/heic": "HEIC" };
const MAX_SCALE = 64;
const STEP = 1.25;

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

// ---------- the viewer ----------

const viewers = new Map();   // tab id → Viewer
const preloaded = new Map(); // source → an image /image already loaded for the tab it opens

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
    this.gallery = null;      // a Gallery while it shows a folder's pictures
    this.seq = 0;
    this.shown = true;
    this.resize(ctx);
    ctx.on("resize", (s) => this.resize(s));
    ctx.on("visible", (shown) => { this.shown = shown; if (shown) this.play(); });
    ctx.on("input", ({ text, paths }) => this.openAll(paths && paths.length ? paths : urlsIn(text) || [text]));
    ctx.on("drop", ({ paths }) => paths && paths.length && this.openAll(paths));
    ctx.on("open", ({ source }) => this.open(source)); // a preview clicked in Paw (/open)
    ctx.on("action", ({ id }) => this.act(id));
    ctx.on("zoom", ({ dir }) => this.act(dir > 0 ? "in" : dir < 0 ? "out" : "fit"));
    ctx.on("key", (k) => this.key(k));
    ctx.on("pointer", (e) => this.pointer(e));
    ctx.on("wheel", (e) => this.wheel(e));
    ctx.on("gesture", (e) => this.gesture(e));
    ctx.on("close", () => { this.release(); if (this.gallery) this.gallery.release(); viewers.delete(ctx.tab); });
    ctx.setPlaceholder(t("Path or URL of an image, or a folder… (or drop one here)"));
    viewers.set(ctx.tab, this);
    const state = ctx.state || {};
    if (Array.isArray(state.list) && state.list.length) {
      // A gallery of a list: back as it was, the image it showed too.
      this.gallery = new Gallery(this, fromList(state.list));
      if (state.source) this.open(state.source); else this.showSet(this.gallery.set);
    } else if (state.source) this.open(state.source);
    else if (state.folder) this.openFolder(state.folder);
    else { ctx.setTitle(t("Image Viewer")); this.chrome(); this.draw(); }
  }

  /** One source: shown; several: a gallery of them. */
  openAll(sources) {
    sources = sources.map((x) => String(x || "").trim()).filter(Boolean);
    if (sources.length > 1) return this.showSet(fromList(sources));
    if (sources.length) this.open(sources[0]);
  }

  /** In the gallery: it gets the events. */
  get g2() { return this.gallery && this.gallery.on ? this.gallery : null; }

  resize({ width, height, dpr }) {
    this.w = width; this.h = height; this.dpr = dpr || 1;
    this.ctx.canvas.width = Math.max(1, Math.round(width * this.dpr));
    this.ctx.canvas.height = Math.max(1, Math.round(height * this.dpr));
    if (this.g2) { this.g2.layout(); this.draw(); return; }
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

  async open(source) {
    source = String(source || "").trim();
    if (!source) return;
    const seq = ++this.seq;
    this.error = "";
    this.loading = source;
    if (this.gallery) this.gallery.on = false;
    this.ctx.setStatus(t("Loading {name}…", { name: source.split("/").filter(Boolean).pop() || source }));
    this.draw();
    let img = preloaded.get(source);
    preloaded.delete(source);
    try {
      if (!img) img = await paw.images.load(source, { tab: this.ctx.tab });
    } catch (e) {
      if (seq !== this.seq) return;
      // Not an image: a folder is shown as a gallery.
      if (!/^https?:/i.test(source)) {
        const f = await paw.images.folder(source, { tab: this.ctx.tab }).catch(() => null);
        if (seq !== this.seq) return;
        if (f) { this.loading = ""; return this.showSet(fromFolder(f)); }
      }
      this.release();
      this.list = null;
      this.loading = "";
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
    // Its gallery stays, for G and Esc, while the image is one of it.
    const gal = this.gallery;
    const inList = gal && !gal.set.folder && gal.index(source) >= 0;
    if (gal && !inList && !(img.path && gal.set.folder && dirname(img.path) === gal.set.folder)) { gal.release(); this.gallery = null; }
    this.ctx.setState(inList ? { source, list: gal.set.images.map((im) => im.source) } : { source: img.path || img.url });
    if (img.mime === "image/gif") this.animate(img, seq);
    img.bytes = null;
    // ← and →: the gallery's list, else the other images in its folder.
    if (inList) {
      this.list = gal.n > 1 ? gal.set.images.map((im) => im.source) : null;
      this.index = gal.index(source);
      gal.sel = Math.max(0, this.index);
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

  // ---------- the gallery ----------
  /** A folder's pictures; `select`: the image to start at. */
  async openFolder(path, select) {
    const seq = ++this.seq;
    this.error = "";
    this.loading = path;
    this.ctx.setStatus(t("Loading {name}…", { name: path.split("/").filter(Boolean).pop() || path }));
    this.draw();
    let f;
    try { f = await paw.images.folder(path, { tab: this.ctx.tab }); } catch (e) {
      if (seq !== this.seq) return;
      this.loading = "";
      this.error = `${t("Couldn't open {source}", { source: path })}\n${e.message}`;
      this.ctx.setStatus("");
      this.chrome();
      this.draw();
      return;
    }
    if (seq !== this.seq) return;
    this.loading = "";
    this.showSet(fromFolder(f), select);
  }

  /** A gallery's pictures (fromFolder or fromList); `select`: the one to start at. */
  showSet(set, select) {
    ++this.seq;
    this.release();
    this.error = "";
    this.loading = "";
    if (!this.gallery || this.gallery.set.key !== set.key) {
      if (this.gallery) this.gallery.release();
      this.gallery = new Gallery(this, set);
    } else if (set.folder) this.gallery.update(set); // a folder listed again
    const g = this.gallery;
    g.on = true;
    const i = select ? g.index(select) : -1;
    if (i >= 0) g.sel = i;
    g.layout();
    g.reveal(g.sel, true);
    this.ctx.setTitle(g.set.name);
    this.ctx.setState(g.set.folder ? { folder: g.set.folder } : { list: g.set.images.map((im) => im.source) });
    this.chrome();
    this.draw();
  }

  /** From an image to its gallery (G, Esc, the Gallery button): the one it
   *  came from, else its folder's. */
  toGallery() {
    if (this.g2) return;
    const path = this.img && this.img.path;
    const gal = this.gallery;
    if (gal && (!gal.set.folder || !path || dirname(path) === gal.set.folder)) {
      return this.showSet(gal.set, gal.set.folder ? path : this.source);
    }
    if (path) this.openFolder(dirname(path), path);
  }

  async animate(img, seq) {
    let gif = null;
    try { gif = gifFrames(img.bytes); } catch (e) { console.warn("image-viewer: GIF frames", e); }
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
    if (id === "open") return this.pick();
    if (id === "gallery") return this.toGallery();
    if (this.g2) return this.g2.act(id);
    if (id === "prev" || id === "next") return this.step(id === "next" ? 1 : -1);
    if (!this.img) return;
    if (id === "fit") { this.fit = true; this.fitIn(); this.chrome(); this.draw(); }
    else if (id === "actual") this.zoomTo(1);
    else if (id === "in") this.zoomTo(this.s * STEP);
    else if (id === "out") this.zoomTo(this.s / STEP);
  }

  async pick() {
    const path = await paw.images.pick({ tab: this.ctx.tab }).catch(() => null);
    if (path) this.open(path);
  }

  step(d) {
    if (!this.list) return;
    this.index = (this.index + d + this.list.length) % this.list.length;
    this.open(this.list[this.index]);
  }

  key(k) {
    if (this.g2) return this.g2.key(k);
    const { key } = k;
    const a = { "+": "in", "=": "in", "-": "out", "_": "out", "0": "fit", "1": "actual", ArrowLeft: "prev", ArrowRight: "next", PageUp: "prev", PageDown: "next", o: "open", O: "open", g: "gallery", G: "gallery", Escape: "gallery" }[key];
    if (a) this.act(a);
  }

  pointer(e) {
    if (this.g2) return this.g2.pointer(e);
    if (e.type === "dblclick") {
      if (!this.img) return;
      if (this.fit || Math.abs(this.s - 1) > 1e-6) this.zoomTo(1, e.x, e.y); else this.act("fit");
      return;
    }
    if (e.type === "pointerdown" && e.button === 0) {
      this.drag = { x: e.x, y: e.y, ox: this.ox, oy: this.oy, moved: false };
    } else if (e.type === "pointermove" && this.drag && e.buttons & 1) {
      const dx = e.x - this.drag.x, dy = e.y - this.drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) this.drag.moved = true;
      if (!this.img) return;
      this.ox = this.drag.ox + dx;
      this.oy = this.drag.oy + dy;
      this.clamp();
      this.draw();
    } else if (e.type === "pointerup") {
      const d = this.drag;
      this.drag = null;
      // A click on an empty viewer picks a file.
      if (d && !d.moved && !this.img && !this.loading) this.pick();
    }
  }

  wheel(e) {
    if (this.g2) return this.g2.wheel(e);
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
    if (this.g2) return this.g2.gesture(e);
    if (!this.img) return;
    if (e.type === "start") this.pinch = this.s;
    else if (e.type === "change" && this.pinch) this.zoomTo(this.pinch * e.scale, e.x, e.y);
    else this.pinch = 0;
  }

  // ---------- the head: status and buttons ----------
  chrome() {
    if (this.g2) return this.g2.chrome();
    const img = this.img;
    const zoom = img ? `${Math.round(this.s * 100)} %` : "";
    if (img) {
      const parts = [`${img.width} × ${img.height}`, TYPE[img.mime] || img.mime, fmtSize(img.size)];
      if (this.anim) parts.push(t("{n} frames", { n: this.anim.frames.length }));
      if (this.list) parts.push(`${this.index + 1}/${this.list.length}`);
      parts.push(zoom);
      this.ctx.setStatus(parts.join(" · "));
    } else if (!this.loading) this.ctx.setStatus("");
    const actions = [{ id: "open", label: t("Open…"), title: t("Open an image file (O)") }];
    if (this.gallery && !this.gallery.set.folder) actions.push({ id: "gallery", label: t("Gallery"), title: t("Back to the gallery (G)") });
    else if ((img && img.path) || this.gallery) actions.push({ id: "gallery", label: t("Gallery"), title: t("All the images in this folder (G)") });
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
    this.ctx.setCursor(img ? "grab" : this.loading ? "progress" : "pointer");
  }

  // ---------- drawing ----------
  draw() {
    const { g, w, h, dpr } = this;
    const theme = this.ctx.theme || {};
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    if (this.g2 && !this.loading) return this.g2.paint(g, theme);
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
    // Nothing to show yet: what to do, that it's loading, or what went wrong.
    const text = this.error ? this.error.split("\n")
      : this.loading ? [t("Loading {name}…", { name: this.loading.split("/").filter(Boolean).pop() || this.loading })]
      : [t("Drop an image here, click to pick one, or type a path or URL below.")];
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
/** What a gallery shows a source as: its file name. */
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

// What a gallery shows: { key, name, folder (its path, or null for a list),
// images: [{ source (a path or URL), name, size? }] }.
const fromFolder = (f) => ({ key: `folder:${f.path}`, name: f.name, folder: f.path, images: f.images.map((im) => ({ source: im.path, name: im.name, size: im.size })) });
const MAX_LIST = 1000;
function fromList(sources) {
  const seen = new Set();
  const list = sources.map(String).filter((x) => x && !seen.has(x) && seen.add(x)).slice(0, MAX_LIST);
  return { key: `list:${list.join("\n")}`, name: list.length === 1 ? t("1 image") : t("{n} images", { n: list.length }), folder: null,
    images: list.map((x) => ({ source: x, name: nameOf(x) })) };
}

// ---------- the gallery: a folder's pictures in a grid ----------
const TILE = { min: 72, max: 400, start: 160, gap: 12, pad: 16, label: 20 };
const THUMBS_AT_ONCE = 4;
const THUMBS_KEPT = 400; // bitmaps; the ones furthest from the view go first

class Gallery {
  constructor(viewer, set) {
    this.v = viewer;
    this.set = set;
    this.on = false;
    this.tile = TILE.start;
    this.sel = 0;
    this.y = 0;               // how far it's scrolled
    this.hover = -1;
    this.thumbs = new Map();  // source → { bitmap, px } | { failed: true }
    this.wanted = new Set();  // sources waiting for a thumbnail, or loading
    this.running = 0;
    this.gen = 0;             // thumbnails asked for before a release are dropped
  }
  get n() { return this.set.images.length; }
  /** The folder listed again: its pictures, the selected one kept. */
  update(set) {
    const at = this.set.images[this.sel];
    this.set = set;
    const i = at ? this.index(at.source) : -1;
    this.sel = i >= 0 ? i : Math.min(this.sel, Math.max(0, this.n - 1));
  }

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
  get contentH() { return 2 * TILE.pad + this.rows * this.rowH - TILE.gap; }
  clampY() { this.y = Math.max(0, Math.min(this.y, this.contentH - this.v.h)); }
  cell(i) {
    const r = Math.floor(i / this.cols), c = i % this.cols;
    return { x: this.x0 + c * (this.tile + TILE.gap), y: TILE.pad + r * this.rowH - this.y };
  }
  at(x, y) {
    const c = Math.floor((x - this.x0) / (this.tile + TILE.gap));
    const r = Math.floor((y + this.y - TILE.pad) / this.rowH);
    if (c < 0 || c >= this.cols || r < 0) return -1;
    const i = r * this.cols + c;
    const p = this.cell(i);
    return i < this.n && x <= p.x + this.tile && y <= p.y + this.tile + TILE.label ? i : -1;
  }
  /** Scroll so picture i is in view (centred when `center`). */
  reveal(i, center) {
    if (!this.n) return;
    const top = TILE.pad + Math.floor(i / this.cols) * this.rowH;
    if (center) this.y = top - (this.v.h - this.rowH) / 2;
    else if (top < this.y + TILE.pad) this.y = top - TILE.pad;
    else if (top + this.rowH > this.y + this.v.h) this.y = top + this.rowH - this.v.h + TILE.pad;
    this.clampY();
  }
  /** Bigger or smaller pictures. */
  resizeTiles(tile, x, y) {
    tile = Math.round(Math.min(TILE.max, Math.max(TILE.min, tile)));
    if (tile === this.tile) return;
    // The picture under the pointer (or the selected one) stays where it is.
    const i = x == null ? this.sel : Math.max(0, this.at(x, y));
    const before = this.cell(i).y;
    this.tile = tile;
    this.layout();
    this.y += this.cell(i).y - before;
    this.clampY();
    this.chrome();
    this.draw();
  }

  // ---------- input ----------
  act(id) {
    if (id === "in") this.resizeTiles(this.tile * STEP);
    else if (id === "out") this.resizeTiles(this.tile / STEP);
    else if (id === "fit") this.resizeTiles(TILE.start);
  }
  select(i) {
    if (!this.n) return;
    this.sel = Math.max(0, Math.min(this.n - 1, i));
    this.reveal(this.sel);
    this.chrome();
    this.draw();
  }
  show(i) {
    const im = this.set.images[i];
    if (!im) return;
    this.sel = i;
    this.v.open(im.source);
  }
  key({ key }) {
    const page = Math.max(1, Math.floor(this.v.h / this.rowH)) * this.cols;
    const moves = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -this.cols, ArrowDown: this.cols, PageUp: -page, PageDown: page };
    if (key in moves) return this.select(this.sel + moves[key]);
    if (key === "Home") return this.select(0);
    if (key === "End") return this.select(this.n - 1);
    if (key === "Enter" || key === " ") return this.show(this.sel);
    const a = { "+": "in", "=": "in", "-": "out", "_": "out", "0": "fit" }[key];
    if (a) return this.act(a);
    if (key === "o" || key === "O") this.v.pick();
  }
  pointer(e) {
    if (e.type === "pointermove") {
      const i = this.at(e.x, e.y);
      if (i !== this.hover) { this.hover = i; this.v.ctx.setCursor(i >= 0 ? "pointer" : "default"); this.draw(); }
    } else if (e.type === "pointerdown" && e.button === 0) {
      this.down = this.at(e.x, e.y);
    } else if (e.type === "pointerup") {
      const i = this.at(e.x, e.y);
      if (i >= 0 && i === this.down) this.show(i);
      this.down = -1;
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
    const im = this.set.images[this.sel];
    const count = this.n === 1 ? t("1 image") : t("{n} images", { n: this.n });
    this.v.ctx.setStatus(im ? [`${this.sel + 1}/${this.n}`, im.name, im.size != null ? fmtSize(im.size) : ""].filter(Boolean).join(" · ") : count);
    this.v.ctx.setActions([
      { id: "open", label: t("Open…"), title: t("Open an image file (O)") },
      { id: "out", label: "−", title: t("Smaller pictures (−)"), disabled: this.tile <= TILE.min },
      { id: "in", label: "+", title: t("Bigger pictures (+)"), disabled: this.tile >= TILE.max },
    ]);
    this.v.ctx.setCursor(this.hover >= 0 ? "pointer" : "default");
  }

  // ---------- drawing ----------
  draw() { if (this.on) this.v.draw(); }
  paint(g, theme) {
    const { w, h, dpr } = this.v;
    if (!this.n) {
      g.font = "400 13px -apple-system, system-ui, sans-serif";
      g.fillStyle = theme.dim || "#8b8f98";
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(t("No images in {folder}", { folder: this.set.name }), w / 2, h / 2);
      return;
    }
    const first = Math.max(0, Math.floor((this.y - TILE.pad) / this.rowH) * this.cols);
    const last = Math.min(this.n - 1, Math.ceil((this.y + h) / this.rowH) * this.cols + this.cols - 1);
    const px = Math.min(1024, Math.ceil((this.tile * dpr) / 64) * 64);
    const fg = theme.fg || "#e4e4e7", dim = theme.dim || "#8b8f98", accent = theme.accent || "#7dcfff";
    g.font = "400 11.5px -apple-system, system-ui, sans-serif";
    g.textAlign = "center";
    g.textBaseline = "middle";
    for (let i = first; i <= last; i++) {
      const im = this.set.images[i];
      const { x, y } = this.cell(i);
      const ts = this.tile;
      // The tile.
      g.fillStyle = theme.dark ? "rgba(255,255,255,0.045)" : "rgba(0,0,0,0.04)";
      roundRect(g, x, y, ts, ts, 8);
      g.fill();
      const th = this.thumbs.get(im.source);
      if (th && th.bitmap) {
        const k = Math.min((ts - 8) / th.bitmap.width, (ts - 8) / th.bitmap.height, th.scale);
        const dw = th.bitmap.width * k, dh = th.bitmap.height * k;
        const dx = x + (ts - dw) / 2, dy = y + (ts - dh) / 2;
        g.save();
        g.fillStyle = this.v.checker(theme);
        g.fillRect(dx, dy, dw, dh);
        g.restore();
        g.imageSmoothingEnabled = true;
        g.imageSmoothingQuality = "high";
        g.drawImage(th.bitmap, dx, dy, dw, dh);
      } else {
        g.fillStyle = dim;
        g.fillText(th && th.failed ? "⚠︎" : "…", x + ts / 2, y + ts / 2);
      }
      if (!th || (th.bitmap && th.px < px * 0.75 && th.px < th.max)) this.want(im.source);
      // The selected one, and the one under the pointer.
      if (i === this.sel || i === this.hover) {
        g.save();
        g.lineWidth = i === this.sel ? 2 : 1;
        g.strokeStyle = i === this.sel ? accent : dim;
        roundRect(g, x - 1, y - 1, ts + 2, ts + 2, 9);
        g.stroke();
        g.restore();
      }
      g.fillStyle = i === this.sel ? fg : dim;
      g.fillText(ellipsize(g, im.name, ts), x + ts / 2, y + ts + TILE.label / 2 + 2);
    }
    this.pump(first, last, px);
    // How far down it is.
    if (this.contentH > h) {
      const bh = Math.max(24, (h * h) / this.contentH);
      const by = (this.y / (this.contentH - h)) * (h - bh);
      g.fillStyle = theme.dark ? "rgba(255,255,255,0.18)" : "rgba(0,0,0,0.18)";
      roundRect(g, w - 6, by + 2, 3, bh - 4, 1.5);
      g.fill();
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
        const p = this.set.images[i].source;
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
          const im = this.set.images[this.index(path)];
          if (im && im.size == null) { im.size = img.size; if (img.url) im.name = img.name; if (im === this.set.images[this.sel]) this.chrome(); }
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
    this.byPath = this.byPath && this.byPath.images === this.set.images ? this.byPath : { images: this.set.images, map: new Map(this.set.images.map((im, i) => [im.source, i])) };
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

// files: Paw's /open previews of images open here when clicked.
paw.tab(KEY, { label: t("Image Viewer"), placeholder: t("Path or URL of an image, or a folder… (or drop one here)"), files: ["image/*"] }, (ctx) => new Viewer(ctx));

/** --right or --below at the start of a command's arguments. */
function splitFlag(args) {
  let rest = String(args || "").trim();
  const flag = rest.match(/^--(right|below|down)(\s+|$)/);
  if (!flag) return { split: null, rest };
  return { split: flag[1] === "right" ? "right" : "down", rest: rest.slice(flag[0].length).trim() };
}

paw.command("image", { description: t("Show an image from disk or the web, in a tab of its own (--right or --below: beside this one)"), usage: t("[--right | --below] <path or URL>") }, async (args, tab) => {
  let { split, rest: source } = splitFlag(args);
  // In a viewer's own tab: show it there.
  const here = tab && viewers.get(tab.id);
  if (here && !split) {
    if (source) here.open(source); else here.pick();
    return "";
  }
  if (!source) {
    source = await paw.images.pick({ tab });
    if (!source) return "";
  }
  // Loaded before the tab opens: a path that isn't there, or a page that
  // isn't an image, is said here instead of in a new tab. A folder: its gallery.
  let img;
  try { img = await paw.images.load(source, { tab }); } catch (e) {
    const f = /^https?:/i.test(source) ? null : await paw.images.folder(source, { tab }).catch(() => null);
    if (!f) throw e;
    await paw.openTab(KEY, { state: { folder: f.path }, title: f.name, split });
    return "";
  }
  const key = img.path || img.url;
  preloaded.set(key, img);
  setTimeout(() => { const left = preloaded.get(key); if (left === img) { preloaded.delete(key); img.bitmap.close(); } }, 30000);
  await paw.openTab(KEY, { state: { source: key }, title: img.name, split });
  return "";
});

/** A command line's words: quotes and backslashes as a shell has them. */
function splitArgs(line) {
  const out = [];
  let cur = null, q = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (q) {
      if (c === q) q = null;
      else if (c === "\\" && q === '"' && i + 1 < line.length) cur += line[++i];
      else cur += c;
    } else if (c === "'" || c === '"') { q = c; cur = cur || ""; }
    else if (c === "\\" && i + 1 < line.length) cur = (cur || "") + line[++i];
    else if (/\s/.test(c)) { if (cur != null) out.push(cur); cur = null; }
    else cur = (cur || "") + c;
  }
  if (cur != null) out.push(cur);
  return out;
}

paw.command("gallery", { description: t("A gallery: a folder's images (the tab's folder when none is given), or the images, paths or URLs, given (--right or --below: beside this tab)"), usage: t("[--right | --below] [folder | image…]") }, async (args, tab) => {
  const { split, rest } = splitFlag(args);
  const words = splitArgs(rest);
  let set;
  if (words.length <= 1 && !isUrl(words[0] || "")) {
    const f = await paw.images.folder(words[0] || ".", { tab });
    if (!f.images.length) return t("No images in {folder}", { folder: f.path });
    set = fromFolder(f);
  } else {
    // The images given; a relative path is the calling tab's folder's (the gallery's tab may have another).
    const cwd = tab && tab.cwd;
    set = fromList(words.map((w) => (isUrl(w) || /^(\/|~|file:)/.test(w) || !cwd ? w : `${cwd.replace(/\/+$/, "")}/${w}`)));
  }
  // In a viewer's own tab: show it there.
  const here = tab && viewers.get(tab.id);
  if (here && !split) { here.showSet(set); return ""; }
  const state = set.folder ? { folder: set.folder } : { list: set.images.map((im) => im.source) };
  await paw.openTab(KEY, { state, title: set.name, split });
  return "";
});
