// Image Viewer: an image from disk or the web in a tab of its own, or in a
// pane beside another tab (a split). JPEG, PNG, GIF (animated too), WebP,
// SVG, AVIF, BMP, ICO, and on macOS TIFF and HEIC.
//
//   /image <path or URL>           in a new tab
//   /image --right <path or URL>   in a pane on the right (--below: under it)
//   /image                         pick a file
//
// In the tab: type a path or URL in the prompt, drop a file, or click Open…
// Clicking the preview Paw's own /open shows of an image shows it here too,
// in a pane on the right.
// Zoom with the buttons, + / − / 0 (fit) / 1 (100 %), ⌘+ / ⌘−, a pinch or
// ⌘-scroll; drag or scroll to move around; double-click switches between fit
// and 100 %; ← and → go to the previous and next image in the folder.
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
    this.seq = 0;
    this.shown = true;
    this.resize(ctx);
    ctx.on("resize", (s) => this.resize(s));
    ctx.on("visible", (shown) => { this.shown = shown; if (shown) this.play(); });
    ctx.on("input", ({ text, paths }) => this.open(paths && paths[0] ? paths[0] : text));
    ctx.on("drop", ({ paths }) => paths && paths[0] && this.open(paths[0]));
    ctx.on("open", ({ source }) => this.open(source)); // a preview clicked in Paw (/open)
    ctx.on("action", ({ id }) => this.act(id));
    ctx.on("zoom", ({ dir }) => this.act(dir > 0 ? "in" : dir < 0 ? "out" : "fit"));
    ctx.on("key", (k) => this.key(k));
    ctx.on("pointer", (e) => this.pointer(e));
    ctx.on("wheel", (e) => this.wheel(e));
    ctx.on("gesture", (e) => this.gesture(e));
    ctx.on("close", () => { this.release(); viewers.delete(ctx.tab); });
    ctx.setPlaceholder(t("Path or URL of an image… (or drop one here)"));
    viewers.set(ctx.tab, this);
    const source = ctx.state && ctx.state.source;
    if (source) this.open(source);
    else { ctx.setTitle(t("Image Viewer")); this.chrome(); this.draw(); }
  }

  resize({ width, height, dpr }) {
    this.w = width; this.h = height; this.dpr = dpr || 1;
    this.ctx.canvas.width = Math.max(1, Math.round(width * this.dpr));
    this.ctx.canvas.height = Math.max(1, Math.round(height * this.dpr));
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
    this.ctx.setStatus(t("Loading {name}…", { name: source.split("/").filter(Boolean).pop() || source }));
    this.draw();
    let img = preloaded.get(source);
    preloaded.delete(source);
    try {
      if (!img) img = await paw.images.load(source, { tab: this.ctx.tab });
    } catch (e) {
      if (seq !== this.seq) return;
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
    this.ctx.setState({ source: img.path || img.url });
    if (img.mime === "image/gif") this.animate(img, seq);
    img.bytes = null;
    this.chrome();
    this.draw();
    // The other images in its folder, for ← and →.
    if (img.path) {
      const list = await paw.images.nearby(img.path).catch(() => []);
      if (seq !== this.seq) return;
      this.list = list.length > 1 ? list : null;
      this.index = this.list ? this.list.indexOf(img.path) : -1;
      this.chrome();
    } else { this.list = null; this.index = -1; }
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

  key({ key }) {
    const k = { "+": "in", "=": "in", "-": "out", "_": "out", "0": "fit", "1": "actual", ArrowLeft: "prev", ArrowRight: "next", PageUp: "prev", PageDown: "next", o: "open", O: "open" }[key];
    if (k) this.act(k);
  }

  pointer(e) {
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
    if (!this.img) return;
    if (e.type === "start") this.pinch = this.s;
    else if (e.type === "change" && this.pinch) this.zoomTo(this.pinch * e.scale, e.x, e.y);
    else this.pinch = 0;
  }

  // ---------- the head: status and buttons ----------
  chrome() {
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
paw.tab(KEY, { label: t("Image Viewer"), placeholder: t("Path or URL of an image… (or drop one here)"), files: ["image/*"] }, (ctx) => new Viewer(ctx));

paw.command("image", { description: t("Show an image from disk or the web, in a tab of its own (--right or --below: beside this one)"), usage: t("[--right | --below] <path or URL>") }, async (args, tab) => {
  let source = String(args || "").trim();
  let split = null;
  const flag = source.match(/^--(right|below|down)(\s+|$)/);
  if (flag) { split = flag[1] === "right" ? "right" : "down"; source = source.slice(flag[0].length).trim(); }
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
  // isn't an image, is said here instead of in a new tab.
  const img = await paw.images.load(source, { tab });
  const key = img.path || img.url;
  preloaded.set(key, img);
  setTimeout(() => { const left = preloaded.get(key); if (left === img) { preloaded.delete(key); img.bitmap.close(); } }, 30000);
  await paw.openTab(KEY, { state: { source: key }, title: img.name, split });
  return "";
});
