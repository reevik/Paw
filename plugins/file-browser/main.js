// File Browser: folders in a tab of their own, and images in another, each in
// a pane beside the tab they were opened from (a split). Paw's /open hands
// them what they show:
//
//   /open                 this tab's folder, in the File Browser
//   /open <folder>        a folder: its files and folders as icons, pictures
//                         as thumbnails, like Finder
//   /open <image>         an image (a path or URL), in the Image tab: JPEG, PNG,
//                         GIF (animated too), WebP, SVG, AVIF, BMP, ICO, and on
//                         macOS TIFF and HEIC
//   /open <URL> <URL> …   web images together, as thumbnails
//
// In a folder: click to select (⌘-click adds or removes one, ⇧-click a run
// of them, drag across the empty space to draw a selection box, ⌘A all);
// double-click (or Return, or ⌘↓) to open: a folder goes in; a file opens
// as /open opens it: an image in the Image tab beside the browser, a text
// file in the terminal's editor in a tab of its own, anything else in its
// app. ⌘↑ or Backspace: the folder it's in; ⌘[ and ⌘]: back and forward;
// type a name's first letters to jump to it; + / −, ⌘-scroll or a pinch:
// bigger or smaller icons. The path bar's folders can be clicked. Sort by
// name, date or size; hidden files on a button.
//
// Like Finder, files can be changed (Paw does it, with the "files-write"
// permission; nothing is overwritten, and removing goes to the Trash): a
// right-click gives a menu (Open, Show in Finder, Get Info, Rename, Duplicate,
// Copy, Cut, Copy Path, Move to Trash; on empty space New Folder, Paste,
// sorting); ⌘C / ⌘X / ⌘V copy, cut and paste (between File Browser tabs too);
// drag the selection onto a folder (or one in the path bar) to move it, with
// ⌥ to copy it; files dropped from Finder come in as Finder takes them
// (moved from the same disk, copied from another); ⌘I: Get Info; ⌘⌫: to
// the Trash, once you've said yes; F2: rename in place.
//
// The agent in the tab beside it hears what it shows (ctx.setContext): the
// folder and the full paths of what's selected (the Image tab: its image),
// with your next message, when that changed.
//
// An image: zoom with the buttons, + / − / 0 (fit) / 1 (100 %), ⌘+ / ⌘−, a
// pinch or ⌘-scroll; drag or scroll to move around; double-click switches
// between fit and 100 %.
//
// Neither tab has a prompt: you type in your agent's tab. Files can be
// dropped on them. Paw lists the folders, reads the files and downloads the
// images (the "files", "files-write" and "images" permissions); this plugin
// never touches the network or the disk itself.

const KEY = "files";
const T = {
  en: {},
  de: {
    "Moved {what} here": "{what} hierher verschoben",
    "Copied {what} here": "{what} hierher kopiert",
    "Not copied: {why}": "Nicht kopiert: {why}",
    "Not moved: {why}": "Nicht verschoben: {why}",
    "Move {what} to the Trash?": "{what} in den Papierkorb legen?",
    "Move to Trash": "In den Papierkorb",
    "Finder's Put Back brings it back.": "„Zurücklegen“ im Finder holt es zurück.",
    "Your file manager can restore it from the Trash.": "Dein Dateimanager kann es aus dem Papierkorb wiederherstellen.",
    "Moved {what} to the Trash": "{what} in den Papierkorb gelegt",
    "Not moved to the Trash: {why}": "Nicht in den Papierkorb gelegt: {why}",
    "Not renamed: {why}": "Nicht umbenannt: {why}",
    "No new folder: {why}": "Kein neuer Ordner: {why}",
    "Adding up…": "Wird zusammengezählt …",
    "Open": "Öffnen",
    "Show in Finder": "Im Finder zeigen",
    "Show in the file manager": "Im Dateimanager zeigen",
    "Open {n} Items": "{n} Objekte öffnen",
    "Get Info": "Informationen",
    "Rename…": "Umbenennen …",
    "Duplicate": "Duplizieren",
    "Copy": "Kopieren",
    "Cut": "Ausschneiden",
    "Copy Path": "Pfad kopieren",
    "Copy Paths": "Pfade kopieren",
    "New Folder": "Neuer Ordner",
    "Paste {what}": "{what} einsetzen",
    "Paste": "Einsetzen",
    "Select All": "Alles auswählen",
    "Sort by Name": "Nach Name sortieren",
    "Sort by Date": "Nach Datum sortieren",
    "Sort by Size": "Nach Größe sortieren",
    "Show Hidden Files": "Versteckte Dateien zeigen",
    "Copied the path": "Pfad kopiert",
    "Copied {n} paths": "{n} Pfade kopiert",
    "{n} of {total} selected": "{n} von {total} ausgewählt",
    "Copy to {folder}": "Nach {folder} kopieren",
    "Move to {folder}": "Nach {folder} verschieben",
    "Application": "Programm",
    "Link (it points nowhere)": "Verknüpfung (zeigt ins Leere)",
    "{ext} file": "{ext}-Datei",
    "File": "Datei",
    "at least {size}": "mindestens {size}",
    "Couldn't read it": "Konnte nicht gelesen werden",
    "Kind": "Art",
    "{size} in {n} items": "{size} in {n} Objekten",
    "Where": "Ort",
    "Created": "Erstellt",
    "Modified": "Geändert",
    "Permissions": "Rechte",
    "read only": "schreibgeschützt",
    "Points to": "Zeigt auf",
    "Yes": "Ja",
    "Folders: {folders} · Files: {files}": "Ordner: {folders} · Dateien: {files}",
    "several folders": "mehrere Ordner",
    "Cut {what}: paste it where it should go with {key}": "{what} ausgeschnitten: mit {key} dort einsetzen, wo es hin soll",
    "Copied {what}: paste it with {key}": "{what} kopiert: mit {key} einsetzen",
    "Copied {what} to {folder}": "{what} nach {folder} kopiert",
    "Moved {what} to {folder}": "{what} nach {folder} verschoben",
    "Moved {moved} and copied {copied} to {folder}": "{moved} nach {folder} verschoben und {copied} kopiert",
    "Image": "Bild",
    "Drop an image here, or open one with /open.": "Zieh ein Bild hierher oder öffne eins mit /open.",
    "File Browser": "Dateibrowser",
    "Fit": "Einpassen",
    "Fit in the view (0)": "In die Ansicht einpassen (0)",
    "Actual size (1)": "Originalgröße (1)",
    "Zoom out (−)": "Verkleinern (−)",
    "Zoom in (+)": "Vergrößern (+)",
    "Loading {name}…": "{name} wird geladen…",
    "{n} frames": "{n} Bilder",
    "Couldn't open {source}": "{source} konnte nicht geöffnet werden",
    "{n} images": "{n} Bilder",
    "1 image": "1 Bild",
    "{n} items": "{n} Objekte",
    "1 item": "1 Objekt",
    "the first {n} shown": "die ersten {n} gezeigt",
    "Folder": "Ordner",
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
    "{name} is open in its app": "{name} ist in seiner App geöffnet",
  },
  tr: {
    "Moved {what} here": "{what} buraya taşındı",
    "Copied {what} here": "{what} buraya kopyalandı",
    "Not copied: {why}": "Kopyalanmadı: {why}",
    "Not moved: {why}": "Taşınmadı: {why}",
    "Move {what} to the Trash?": "{what} Çöp Sepeti'ne atılsın mı?",
    "Move to Trash": "Çöp Sepeti'ne At",
    "Finder's Put Back brings it back.": "Finder'daki Geri Koy ile geri alınabilir.",
    "Your file manager can restore it from the Trash.": "Dosya yöneticiniz Çöp Sepeti'nden geri yükleyebilir.",
    "Moved {what} to the Trash": "{what} Çöp Sepeti'ne atıldı",
    "Not moved to the Trash: {why}": "Çöp Sepeti'ne atılmadı: {why}",
    "Not renamed: {why}": "Yeniden adlandırılmadı: {why}",
    "No new folder: {why}": "Yeni klasör oluşturulmadı: {why}",
    "Adding up…": "Hesaplanıyor…",
    "Open": "Aç",
    "Show in Finder": "Finder'da Göster",
    "Show in the file manager": "Dosya yöneticisinde göster",
    "Open {n} Items": "{n} Öğeyi Aç",
    "Get Info": "Bilgi Al",
    "Rename…": "Yeniden Adlandır…",
    "Duplicate": "Çoğalt",
    "Copy": "Kopyala",
    "Cut": "Kes",
    "Copy Path": "Yolu Kopyala",
    "Copy Paths": "Yolları Kopyala",
    "New Folder": "Yeni Klasör",
    "Paste {what}": "{what} Yapıştır",
    "Paste": "Yapıştır",
    "Select All": "Tümünü Seç",
    "Sort by Name": "Ada Göre Sırala",
    "Sort by Date": "Tarihe Göre Sırala",
    "Sort by Size": "Boyuta Göre Sırala",
    "Show Hidden Files": "Gizli Dosyaları Göster",
    "Copied the path": "Yol kopyalandı",
    "Copied {n} paths": "{n} yol kopyalandı",
    "{n} of {total} selected": "{total} öğeden {n} tanesi seçili",
    "Copy to {folder}": "{folder} klasörüne kopyala",
    "Move to {folder}": "{folder} klasörüne taşı",
    "Application": "Uygulama",
    "Link (it points nowhere)": "Bağlantı (hiçbir yeri göstermiyor)",
    "{ext} file": "{ext} dosyası",
    "File": "Dosya",
    "at least {size}": "en az {size}",
    "Couldn't read it": "Okunamadı",
    "Kind": "Tür",
    "{size} in {n} items": "{n} öğede {size}",
    "Where": "Konum",
    "Created": "Oluşturulma",
    "Modified": "Değiştirilme",
    "Permissions": "İzinler",
    "read only": "salt okunur",
    "Points to": "Hedef",
    "Yes": "Evet",
    "Folders: {folders} · Files: {files}": "Klasör: {folders} · Dosya: {files}",
    "several folders": "birkaç klasör",
    "Cut {what}: paste it where it should go with {key}": "{what} kesildi: gideceği yere {key} ile yapıştırın",
    "Copied {what}: paste it with {key}": "{what} kopyalandı: {key} ile yapıştırın",
    "Copied {what} to {folder}": "{what}, {folder} klasörüne kopyalandı",
    "Moved {what} to {folder}": "{what}, {folder} klasörüne taşındı",
    "Moved {moved} and copied {copied} to {folder}": "{moved} {folder} klasörüne taşındı, {copied} kopyalandı",
    "Image": "Görsel",
    "Drop an image here, or open one with /open.": "Buraya bir görsel bırakın ya da /open ile bir tane açın.",
    "File Browser": "Dosya Tarayıcı",
    "Fit": "Sığdır",
    "Fit in the view (0)": "Görünüme sığdır (0)",
    "Actual size (1)": "Gerçek boyut (1)",
    "Zoom out (−)": "Uzaklaştır (−)",
    "Zoom in (+)": "Yakınlaştır (+)",
    "Loading {name}…": "{name} yükleniyor…",
    "{n} frames": "{n} kare",
    "Couldn't open {source}": "{source} açılamadı",
    "{n} images": "{n} görsel",
    "1 image": "1 görsel",
    "{n} items": "{n} öğe",
    "1 item": "1 öğe",
    "the first {n} shown": "ilk {n} tanesi gösteriliyor",
    "Folder": "Klasör",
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

// Copy or Cut in one File Browser tab, Paste in any of them: { op, paths }.
let clip = null;
/** "“name”" for one item, "3 items" for more. */
const what = (paths) => (paths.length === 1 ? `“${nameOf(paths[0])}”` : t("{n} items", { n: paths.length }));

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

// ---------- what both tabs share: the canvas, and a message on it ----------

class Pane {
  constructor(ctx) {
    this.ctx = ctx;
    this.g = ctx.canvas.getContext("2d");
    this.error = ""; this.loading = "";
    this.seq = 0;
    this.shown = true;
    this.size(ctx);
  }
  size({ width, height, dpr }) {
    this.w = width; this.h = height; this.dpr = dpr || 1;
    this.ctx.canvas.width = Math.max(1, Math.round(width * this.dpr));
    this.ctx.canvas.height = Math.max(1, Math.round(height * this.dpr));
  }
  /** The canvas cleared; its theme. */
  clear() {
    const { g, w, h, dpr } = this;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    return this.ctx.theme || {};
  }
  /** Nothing to show: that it's loading, what went wrong, or `idle`. */
  message(theme, idle) {
    const { g, w, h } = this;
    const text = this.error ? this.error.split("\n")
      : this.loading ? [t("Loading {name}…", { name: nameOf(this.loading) || this.loading })]
      : [idle];
    const dim = theme.dim || "#8b8f98";
    const rows = [];
    text.forEach((line, i) => {
      const font = `${i === 0 && this.error ? 600 : 400} ${i === 0 ? 14 : 12.5}px -apple-system, system-ui, sans-serif`;
      g.font = font;
      for (const l of wrap(g, line, Math.max(80, w - 48))) rows.push({ l, font, color: i === 0 && this.error ? "#e5534b" : dim });
    });
    g.textAlign = "center";
    g.textBaseline = "middle";
    rows.forEach((r, i) => {
      g.font = r.font;
      g.fillStyle = r.color;
      g.fillText(r.l, w / 2, h / 2 + (i - (rows.length - 1) / 2) * 20);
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

// ---------- the File Browser tab: a folder, or a list of web images ----------

class FolderTab extends Pane {
  constructor(ctx) {
    super(ctx);
    this.browser = null;           // a Browser
    this.back = []; this.fwd = []; // folders, for ⌘[ and ⌘]
    ctx.on("resize", (s) => { this.size(s); if (this.browser) this.browser.layout(); this.draw(); });
    ctx.on("visible", (shown) => { this.shown = shown; if (shown) this.refresh(); });
    ctx.on("drop", ({ paths, x, y }) => paths && paths.length && this.dropped(paths, x, y));
    ctx.on("dropover", ({ x, y }) => this.browser && this.browser.on && this.browser.dragOver(x, y));
    // Paw's /open: { folder }, or { list } of web images.
    ctx.on("open", (w) => (w.folder ? this.openFolder(w.folder) : w.list ? this.showSet(fromList(w.list)) : null));
    ctx.on("action", ({ id }) => this.browser && this.browser.act(id));
    ctx.on("zoom", ({ dir }) => this.browser && this.browser.act(dir > 0 ? "in" : dir < 0 ? "out" : "fit"));
    ctx.on("key", (k) => this.browser && this.browser.key(k));
    ctx.on("pointer", (e) => this.browser && this.browser.pointer(e));
    ctx.on("wheel", (e) => this.browser && this.browser.wheel(e));
    ctx.on("gesture", (e) => this.browser && this.browser.gesture(e));
    ctx.on("close", () => { if (this.browser) this.browser.release(); });
    ctx.setTitle(t("File Browser"));
    this.chrome();
    this.draw();
    const state = ctx.state || {};
    prefsReady.then(() => {
      if (Array.isArray(state.list) && state.list.length) this.showSet(fromList(state.list));
      else this.openFolder(state.folder || (state.source ? dirname(state.source) : ".")); // a new tab: its folder
    });
  }

  /** The folder shown. */
  get here() { return (this.browser && this.browser.set.folder) || ""; }

  /** Dropped on the tab: with a folder shown, into it (or into the folder
   *  dropped on): moved from the same disk, copied from another, as Finder
   *  does; else a folder is shown, a file
   *  opens, several files: their pictures. */
  async dropped(paths, x, y) {
    const b = this.browser;
    if (b && b.on && b.set.folder) {
      const target = x != null ? b.folderAt(x, y) : null;
      b.dropAt = null;
      return this.dropInto(paths, target ? target.path : b.set.folder, "drop", x, y);
    }
    if (paths.length > 1) return this.showSet(fromList(paths));
    const seq = ++this.seq;
    const l = await paw.files.list(paths[0], { tab: this.ctx.tab, hidden: prefs.hidden }).catch(() => null);
    if (seq !== this.seq) return;
    if (l) this.showSet(fromListing(l)); else this.openOutside(paths[0]);
  }

  // ---------- changing files (Paw does it: the "files-write" permission) ----------

  /** The selected items' paths (none in a list of web images). */
  chosenPaths() { const b = this.browser; return b && b.on && b.set.folder ? b.chosenItems().map((it) => it.source) : []; }

  /** Where a popup about the selection goes: by the pointer, else by the selected item. */
  spot(x, y) {
    if (x != null) return { x, y };
    const b = this.browser, c = b && b.n ? b.cell(b.sel) : null;
    return c ? { x: c.x + b.tile / 2, y: Math.max(BAR, c.y + b.tile / 2) } : { x: this.w / 2, y: BAR + 40 };
  }

  /** What's in the folder now, and these selected (where they went). */
  async relist(chosen) {
    const b = this.browser;
    if (!b || !b.set.folder) return;
    await this.openFolder(b.set.folder, null, "reload");
    if (this.browser && chosen && chosen.length) { this.browser.chooseSources(chosen); this.browser.chrome(); this.draw(); }
  }

  /** "Not copied: a.txt: why" for what failed; else `ok`. */
  report(out, ok, notDone) {
    if (out.failed.length) this.ctx.setStatus(t(notDone, { why: out.failed.slice(0, 2).join("; ") + (out.failed.length > 2 ? ` (+${out.failed.length - 2})` : "") }));
    else if (ok) this.ctx.setStatus(ok);
  }

  copyChosen(cut) {
    const paths = this.chosenPaths();
    if (!paths.length) return;
    clip = { op: cut ? "cut" : "copy", paths };
    this.ctx.setStatus(t(cut ? "Cut {what}: paste it where it should go with {key}" : "Copied {what}: paste it with {key}", { what: what(paths), key: `${MOD}V` }));
    this.draw();
  }

  /** ⌘V: what was copied, copied here; what was cut, moved here. */
  async paste() {
    const b = this.browser;
    if (!clip || !b || !b.set.folder) return;
    const { op, paths } = clip;
    try {
      if (op === "cut") {
        const out = await paw.files.move(paths, b.set.folder);
        clip = null;
        await this.relist(out.done);
        this.report(out, t("Moved {what} here", { what: what(out.done) }), "Not moved: {why}");
      } else {
        const out = await paw.files.copy(paths, b.set.folder);
        await this.relist(out.done);
        this.report(out, t("Copied {what} here", { what: what(out.done) }), "Not copied: {why}");
      }
    } catch (e) { this.ctx.setStatus(t(op === "cut" ? "Not moved: {why}" : "Not copied: {why}", { why: e.message })); }
  }

  async duplicate() {
    const b = this.browser, paths = this.chosenPaths();
    if (!paths.length) return;
    try {
      const out = await paw.files.copy(paths, b.set.folder);
      await this.relist(out.done);
      this.report(out, "", "Not copied: {why}");
    } catch (e) { this.ctx.setStatus(t("Not copied: {why}", { why: e.message })); }
  }

  /** Into a folder: "move" (dragged here), "copy" (with ⌥), or "drop" (from
   *  Finder: moved on the same disk, copied from another, as Finder does). */
  async dropInto(paths, folder, how, x, y) {
    // Already in that folder: nothing to move, and no copies made of a drop from there.
    const todo = paths.filter((p) => dirname(p) !== folder && p !== folder);
    if (!todo.length) return;
    const name = nameOf(folder) || "/";
    const notDone = how === "copy" ? "Not copied: {why}" : "Not moved: {why}";
    try {
      const out = await paw.files[how](todo, folder);
      const copied = new Set(out.copied || (how === "copy" ? out.done : []));
      const moved = out.done.filter((p) => !copied.has(p));
      // What moved isn't where it was cut from any more.
      if (clip && moved.length) clip.paths = clip.paths.filter((p) => !(todo.includes(p) && moved.includes(`${folder.replace(/\/$/, "")}/${nameOf(p)}`)));
      await this.relist(folder === this.here ? out.done : []);
      const ok = !copied.size ? t("Moved {what} to {folder}", { what: what(moved), folder: name })
        : !moved.length ? t("Copied {what} to {folder}", { what: what(out.done), folder: name })
        : t("Moved {moved} and copied {copied} to {folder}", { moved: what(moved), copied: what([...copied]), folder: name });
      this.report(out, out.done.length ? ok : "", notDone);
    } catch (e) { this.ctx.setStatus(t(notDone, { why: e.message })); }
  }

  /** ⌘⌫: to the Trash, once you've said yes. */
  async trashChosen(x, y) {
    const paths = this.chosenPaths();
    if (!paths.length) return;
    const at = this.spot(x, y);
    const yes = await paw.ui.confirm(t("Move {what} to the Trash?", { what: what(paths) }), {
      tab: this.ctx.tab, x: at.x, y: at.y, yes: t("Move to Trash"), detail: IS_MAC ? t("Finder's Put Back brings it back.") : t("Your file manager can restore it from the Trash."),
    }).catch(() => false);
    if (!yes) return;
    try {
      const out = await paw.files.trash(paths);
      if (clip) clip.paths = clip.paths.filter((p) => !out.done.includes(p));
      await this.relist([]);
      this.report(out, t("Moved {what} to the Trash", { what: what(out.done) }), "Not moved to the Trash: {why}");
    } catch (e) { this.ctx.setStatus(t("Not moved to the Trash: {why}", { why: e.message })); }
  }

  /** A new name, typed where the name is (Return keeps it, Esc doesn't). */
  async renameChosen() {
    const b = this.browser, paths = this.chosenPaths();
    if (paths.length !== 1) return;
    await this.renameAt(paths[0]);
  }
  async renameAt(path) {
    const b = this.browser;
    const i = b.index(path);
    if (i < 0) return;
    b.reveal(i);
    this.draw();
    const it = b.set.items[i], c = b.cell(i);
    const dot = it.kind === "folder" ? -1 : it.name.lastIndexOf(".");
    const name = await paw.ui.input({
      tab: this.ctx.tab, x: c.x - 10, y: c.y + b.tile + 2, width: b.tile + 20, height: 20,
      value: it.name, select: [0, dot > 0 ? dot : it.name.length], align: "center",
    }).catch(() => null);
    if (name == null || !name.trim() || name.trim() === it.name) return;
    try {
      const to = await paw.files.rename(path, name.trim());
      if (clip) clip.paths = clip.paths.map((p) => (p === path ? to : p));
      await this.relist([to]);
    } catch (e) { this.ctx.setStatus(t("Not renamed: {why}", { why: e.message })); }
  }

  /** A new folder here, "untitled folder", its name ready to type over. */
  async newFolder() {
    const b = this.browser;
    if (!b || !b.set.folder) return;
    try {
      const p = await paw.files.newFolder(b.set.folder);
      await this.relist([p]);
      await this.renameAt(p);
    } catch (e) { this.ctx.setStatus(t("No new folder: {why}", { why: e.message })); }
  }

  /** ⌘I: Get Info for the selection (or the folder shown). */
  async showInfo() {
    const b = this.browser;
    if (!b || !b.on || !b.set.folder) return;
    const items = b.chosenItems();
    const paths = items.length ? items.map((it) => it.source) : [b.set.folder];
    const item = items.length === 1 ? items[0] : !items.length ? { kind: "folder", name: b.set.name, source: b.set.folder } : null;
    const seq = (this.infoSeq = (this.infoSeq || 0) + 1);
    b.info = { title: paths.length > 1 ? t("{n} items", { n: paths.length }) : nameOf(paths[0]) || "/", sub: t("Adding up…"), item, rows: [] };
    this.draw();
    const infos = (await Promise.all(paths.slice(0, 500).map((p) => paw.files.info(p).catch(() => null)))).filter(Boolean);
    if (seq !== this.infoSeq || !this.browser || this.browser.info !== b.info) return;
    b.info = infoPanel(infos, paths.length, item);
    this.draw();
  }

  /** Right-click: a menu for what's there (the selection, or the folder). */
  async menuAt(x, y) {
    const b = this.browser;
    if (!b || !b.on || y < BAR) return;
    const i = b.at(x, y);
    if (i >= 0 && !b.chosen.has(b.set.items[i].source)) b.chooseOnly(i);
    if (i < 0) b.chosen = new Set();
    b.chrome();
    this.draw();
    const items = i >= 0 ? this.itemMenu(b) : this.folderMenu(b);
    if (!items.length) return;
    const id = await paw.ui.menu(items, { tab: this.ctx.tab, x, y }).catch(() => null);
    if (id) this.run(id, x, y);
  }
  itemMenu(b) {
    const chosen = b.chosenItems(), one = chosen.length === 1;
    if (!b.set.folder) return [{ id: "open", label: t("Open") }];
    const reveal = IS_MAC ? t("Show in Finder") : t("Show in the file manager");
    return [
      { id: "open", label: one ? t("Open") : t("Open {n} Items", { n: chosen.length }), sub: "↩" },
      { id: "reveal", label: reveal },
      { id: "info", label: t("Get Info"), sub: `${MOD}I` },
      "-",
      { id: "rename", label: t("Rename…"), disabled: !one },
      { id: "duplicate", label: t("Duplicate") },
      { id: "copy", label: t("Copy"), sub: `${MOD}C` },
      { id: "cut", label: t("Cut"), sub: `${MOD}X` },
      { id: "copy-path", label: one ? t("Copy Path") : t("Copy Paths") },
      "-",
      { id: "trash", label: t("Move to Trash"), sub: `${MOD}⌫` },
    ];
  }
  folderMenu(b) {
    if (!b.set.folder) return [];
    const reveal = IS_MAC ? t("Show in Finder") : t("Show in the file manager");
    return [
      { id: "new-folder", label: t("New Folder") },
      { id: "paste", label: clip && clip.paths.length ? t("Paste {what}", { what: what(clip.paths) }) : t("Paste"), sub: `${MOD}V`, disabled: !(clip && clip.paths.length) },
      "-",
      { id: "info", label: t("Get Info"), sub: `${MOD}I` },
      { id: "reveal", label: reveal },
      { id: "copy-path", label: t("Copy Path") },
      { id: "select-all", label: t("Select All"), sub: `${MOD}A` },
      "-",
      { id: "sort-name", label: t("Sort by Name"), check: prefs.sort === "name" },
      { id: "sort-date", label: t("Sort by Date"), check: prefs.sort === "date" },
      { id: "sort-size", label: t("Sort by Size"), check: prefs.sort === "size" },
      { id: "hidden", label: t("Show Hidden Files"), check: prefs.hidden },
    ];
  }
  run(id, x, y) {
    const b = this.browser;
    if (!b) return;
    const paths = this.chosenPaths();
    switch (id) {
      case "open": return b.openChosen();
      case "reveal": return paw.files.reveal(paths[0] || b.set.folder).catch((e) => this.ctx.setStatus(e.message));
      case "info": return this.showInfo();
      case "rename": return this.renameChosen();
      case "duplicate": return this.duplicate();
      case "copy": return this.copyChosen(false);
      case "cut": return this.copyChosen(true);
      case "copy-path": {
        const list = paths.length ? paths : [b.set.folder];
        return paw.files.copyPaths(list).then(() => this.ctx.setStatus(list.length === 1 ? t("Copied the path") : t("Copied {n} paths", { n: list.length }))).catch((e) => this.ctx.setStatus(e.message));
      }
      case "trash": return this.trashChosen(x, y);
      case "new-folder": return this.newFolder();
      case "paste": return this.paste();
      case "select-all": return b.key({ key: "a", mod: true });
      case "sort-name": case "sort-date": case "sort-size": return b.sortBy(id.slice(5));
      case "hidden": return b.act("hidden");
    }
  }

  /** A file opened by Paw, as /open does: an image beside this tab, text in
   *  a tab of its own (its editor), anything else in its app. */
  async openOutside(path) {
    const name = nameOf(path);
    try {
      const kind = await paw.files.open(path, { tab: this.ctx.tab });
      if (kind === "file" || kind === "folder") this.ctx.setStatus(t("{name} is open in its app", { name }));
    } catch (e) {
      this.ctx.setStatus(`${t("Couldn't open {source}", { source: name })}: ${e.message}`);
    }
  }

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
    const b = this.browser;
    if (!b || !b.on || !b.set.folder || this.loading || Date.now() - (this.listedAt || 0) < 2000) return;
    this.openFolder(b.set.folder, b.selected(), "reload");
  }
  up() {
    const b = this.browser;
    if (b && b.set.parent) this.openFolder(b.set.parent, b.set.folder);
  }
  goBack() { if (this.back.length) this.openFolder(this.back.pop(), this.here, "back"); }
  goForward() { if (this.fwd.length) this.openFolder(this.fwd.pop(), null, "fwd"); }

  chrome() {
    if (this.browser && this.browser.on) return this.browser.chrome();
    tellAgent(this.ctx, "");
    if (!this.loading) this.ctx.setStatus("");
    this.ctx.setActions([]);
    this.ctx.setCursor(this.loading ? "progress" : "default");
  }
  draw() {
    const theme = this.clear();
    if (this.browser && this.browser.on) return this.browser.paint(this.g, theme); // while another folder loads, too
    this.message(theme, "");
  }
}

// ---------- the Image tab: one image, from Paw's /open or the File Browser ----------

class Viewer extends Pane {
  constructor(ctx) {
    super(ctx);
    this.img = null;          // what paw.images.load gave
    this.anim = null;         // { frames: [{ bitmap, delay }], i, timer }
    this.fit = true;
    this.s = 1; this.ox = 0; this.oy = 0;
    ctx.on("resize", (s) => this.resize(s));
    ctx.on("visible", (shown) => { this.shown = shown; if (shown) this.play(); });
    ctx.on("drop", ({ paths }) => paths && paths.length && this.open(paths[0]));
    ctx.on("open", ({ source }) => this.open(source)); // Paw's /open, or the File Browser
    ctx.on("action", ({ id }) => this.act(id));
    ctx.on("zoom", ({ dir }) => this.act(dir > 0 ? "in" : dir < 0 ? "out" : "fit"));
    ctx.on("key", (k) => this.key(k));
    ctx.on("pointer", (e) => this.pointer(e));
    ctx.on("wheel", (e) => this.wheel(e));
    ctx.on("gesture", (e) => this.gesture(e));
    ctx.on("close", () => this.release());
    ctx.setTitle(t("Image"));
    const state = ctx.state || {};
    if (state.source) this.open(state.source);
    else { this.chrome(); this.draw(); }
  }

  resize(s) {
    this.size(s);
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
    this.ctx.setStatus(t("Loading {name}…", { name: nameOf(source) }));
    this.draw();
    let img;
    try {
      img = await paw.images.load(source, { tab: this.ctx.tab });
    } catch (e) {
      if (seq !== this.seq) return;
      this.release();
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
    if (!this.img) return;
    if (id === "fit") { this.fit = true; this.fitIn(); this.chrome(); this.draw(); }
    else if (id === "actual") this.zoomTo(1);
    else if (id === "in") this.zoomTo(this.s * STEP);
    else if (id === "out") this.zoomTo(this.s / STEP);
  }

  key({ key, mod }) {
    const a = { "+": "in", "=": "in", "-": "out", "_": "out", "0": "fit", "1": "actual" }[key];
    if (a && !mod) this.act(a);
  }

  pointer(e) {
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
    if (img) {
      const parts = [`${img.width} × ${img.height}`, TYPE[img.mime] || img.mime, fmtSize(img.size)];
      if (this.anim) parts.push(t("{n} frames", { n: this.anim.frames.length }));
      parts.push(`${Math.round(this.s * 100)} %`);
      this.ctx.setStatus(parts.join(" · "));
      tellAgent(this.ctx, `The Image tab shows ${img.path || img.url} (${img.width} × ${img.height}, ${TYPE[img.mime] || img.mime}, ${img.size} bytes).`);
      const actual = !this.fit && Math.abs(this.s - 1) < 1e-6;
      this.ctx.setActions([
        { id: "out", label: "−", title: t("Zoom out (−)") },
        { id: "fit", label: t("Fit"), title: t("Fit in the view (0)"), on: this.fit },
        { id: "actual", label: "100 %", title: t("Actual size (1)"), on: actual },
        { id: "in", label: "+", title: t("Zoom in (+)") },
      ]);
    } else {
      if (!this.loading) this.ctx.setStatus("");
      this.ctx.setActions([]);
      tellAgent(this.ctx, "");
    }
    this.ctx.setCursor(img ? "grab" : this.loading ? "progress" : "default");
  }

  // ---------- drawing ----------
  draw() {
    const theme = this.clear();
    const { g } = this;
    const bitmap = this.anim ? this.anim.frames[this.anim.i].bitmap : this.img && this.img.bitmap;
    if (!bitmap) return this.message(theme, t("Drop an image here, or open one with /open."));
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
    this.sel = 0;             // the item the keys move from (the last one clicked)
    this.chosen = new Set();  // the selected items' sources
    this.anchor = 0;          // where ⇧-click and ⇧-arrows extend from
    this.press = null;        // a button held: on an item, or drawing a selection box
    this.drag = null;         // items being dragged: { paths, x, y, target }
    this.band = null;         // the selection box, in content coordinates
    this.dropAt = null;       // the folder (index) or path-bar folder (path) under a drag
    this.info = null;         // Get Info's panel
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
  /** The selected items, in the order shown. */
  chosenItems() { return this.set.items.filter((it) => this.chosen.has(it.source)); }
  chooseOnly(i) {
    const it = this.set.items[i];
    this.chosen = new Set(it ? [it.source] : []);
    if (it) this.sel = this.anchor = i;
  }
  toggle(i) {
    const it = this.set.items[i];
    if (!it) return;
    if (this.chosen.has(it.source)) this.chosen.delete(it.source); else this.chosen.add(it.source);
    this.sel = this.anchor = i;
  }
  /** Everything from the anchor to i. */
  extendTo(i) {
    const a = Math.min(this.anchor, this.n - 1), lo = Math.min(a, i), hi = Math.max(a, i);
    this.chosen = new Set(this.set.items.slice(lo, hi + 1).map((it) => it.source));
    this.sel = i;
  }
  /** These, selected (after a copy or a move: where they are now). */
  chooseSources(paths) {
    const found = paths.filter((p) => this.index(p) >= 0);
    this.chosen = new Set(found);
    if (found.length) { this.sel = this.anchor = this.index(found[0]); this.reveal(this.sel); }
  }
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
    this.chosen = new Set([...this.chosen].filter((p) => this.index(p) >= 0));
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
    if (id === "sort") return this.sortBy({ name: "date", date: "size", size: "name" }[prefs.sort] || "name");
    if (id === "hidden") {
      prefs.hidden = !prefs.hidden;
      savePrefs();
      if (this.set.folder) this.v.openFolder(this.set.folder, this.selected(), "reload");
    }
  }
  sortBy(by) {
    prefs.sort = by;
    savePrefs();
    const at = this.selected();
    this.sortItems();
    if (at) this.sel = this.anchor = Math.max(0, this.index(at));
    this.layout();
    this.reveal(this.sel, true);
    this.chrome();
    this.draw();
  }
  /** The keys' selection: just that one (⇧: from the anchor to it). */
  select(i, extend) {
    if (!this.n) return;
    i = Math.max(0, Math.min(this.n - 1, i));
    if (extend) this.extendTo(i); else this.chooseOnly(i);
    this.reveal(this.sel);
    this.chrome();
    this.draw();
  }
  selectSource(source, center) {
    const i = this.index(source);
    if (i < 0) return;
    this.chooseOnly(i);
    if (this.cols) this.reveal(i, center);
  }
  /** Double-click, Return: a folder goes in (an app opens); a file opens
   *  as /open opens it (an image beside this tab, text in its own tab). */
  openItem(i) {
    const it = this.set.items[i];
    if (!it) return;
    this.chooseOnly(i);
    if (it.kind === "folder" && !/\.app$/i.test(it.name)) return this.v.openFolder(it.source);
    this.v.openOutside(it.source);
  }
  /** Return with several selected: a folder goes in, else each file opens (ten at most). */
  openChosen() {
    const items = this.chosenItems();
    if (items.length <= 1) return this.openItem(items.length ? this.index(items[0].source) : this.sel);
    const folder = items.find((it) => it.kind === "folder" && !/\.app$/i.test(it.name));
    if (folder) return this.v.openFolder(folder.source);
    for (const it of items.slice(0, 10)) this.v.openOutside(it.source);
  }
  key({ key, alt, shift, mod }) {
    if (this.info && (key === "Escape" || (mod && key === "i"))) { this.info = null; this.draw(); return; }
    if (mod && key === "a") { this.chosen = new Set(this.set.items.map((it) => it.source)); this.chrome(); this.draw(); return; }
    if (mod && (key === "c" || key === "x")) return this.v.copyChosen(key === "x");
    if (mod && key === "v") return this.v.paste();
    if (mod && key === "i") return this.v.showInfo();
    if ((mod && (key === "Backspace" || key === "Delete")) || (key === "Delete" && !IS_MAC)) return this.v.trashChosen();
    if (key === "F2") return this.v.renameChosen();
    if (key === "Escape" && this.drag) { this.drag = null; this.press = null; this.dropAt = null; this.draw(); return; }
    if (key === "Backspace" || ((mod || alt) && key === "ArrowUp")) return this.v.up();
    if ((mod && key === "[") || (alt && key === "ArrowLeft")) return this.v.goBack();
    if ((mod && key === "]") || (alt && key === "ArrowRight")) return this.v.goForward();
    if (mod && key === "ArrowDown") return this.openChosen();
    if (mod) return;
    const page = Math.max(1, Math.floor(this.viewH / this.rowH)) * this.cols;
    const moves = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -this.cols, ArrowDown: this.cols, PageUp: -page, PageDown: page };
    // Nothing selected yet: the first arrow selects where the keys are.
    if (key in moves) return this.select(this.chosen.size ? this.sel + moves[key] : this.sel, shift);
    if (key === "Home") return this.select(0, shift);
    if (key === "End") return this.select(this.n - 1, shift);
    if (key === "Enter" || key === " ") return this.openChosen();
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
  /** A folder to drop on at x, y: { path, i } (a folder in the grid, not one
   *  being dragged, not an app) or { path, crumb } (one in the path bar). */
  folderAt(x, y, except) {
    const c = this.crumbAt(x, y);
    if (c) return { path: c.path, crumb: c.path };
    const i = this.at(x, y);
    const it = this.set.items[i];
    if (!it || it.kind !== "folder" || /\.app$/i.test(it.name) || (except && except.has(it.source))) return null;
    return { path: it.source, i };
  }
  pointer(e) {
    if (e.type === "contextmenu") { this.press = null; return this.v.menuAt(e.x, e.y); }
    // Get Info's panel: a click outside it (or on its ✕) closes it.
    if (this.info) {
      if (e.type === "pointerdown") {
        const r = this.info.rect, c = this.info.close;
        const inR = (q) => q && e.x >= q.x && e.x <= q.x + q.w && e.y >= q.y && e.y <= q.y + q.h;
        if (!inR(r) || inR(c)) { this.info = null; this.draw(); }
      }
      return;
    }
    if ((e.type === "pointermove" || e.type === "pointerleave") && this.press && e.buttons & 1) return this.dragMove(e);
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
      if (IS_MAC && e.ctrl) return; // ⌃-click: its menu comes as "contextmenu"
      this.downCrumb = this.crumbAt(e.x, e.y);
      if (this.downCrumb) return;
      const add = IS_MAC ? e.meta : e.ctrl;
      const i = this.at(e.x, e.y);
      if (i >= 0) {
        const it = this.set.items[i];
        let only = false;
        if (add) this.toggle(i);
        else if (e.shift) this.extendTo(i);
        else if (!this.chosen.has(it.source)) this.chooseOnly(i);
        else only = true; // already selected: it may be dragged with the others
        this.press = { i, x: e.x, y: e.y, only };
      } else {
        if (!add && !e.shift) this.chosen = new Set();
        this.press = { band: true, x: e.x, y: e.y + this.y, base: new Set(this.chosen) };
      }
      this.chrome();
      this.draw();
    } else if (e.type === "pointerup") {
      const p = this.press;
      this.press = null;
      if (this.drag) {
        const d = this.drag;
        this.drag = null;
        this.dropAt = null;
        this.v.ctx.setCursor("default");
        this.draw();
        if (d.target) this.v.dropInto(d.paths, d.target.path, e.alt ? "copy" : "move", e.x, e.y);
        return;
      }
      if (this.band) { this.band = null; this.draw(); return; }
      const c = this.crumbAt(e.x, e.y);
      if (c && this.downCrumb && c.path === this.downCrumb.path) { this.downCrumb = null; return this.v.openFolder(c.path, this.set.folder); }
      if (p && p.only && this.at(e.x, e.y) === p.i) { this.chooseOnly(p.i); this.chrome(); this.draw(); }
    } else if (e.type === "dblclick") {
      const i = this.at(e.x, e.y);
      if (i >= 0 && !e.shift && !e.meta && !e.ctrl) this.openItem(i);
    }
  }
  /** The button held and moved: drag the selection (onto a folder), or draw a selection box. */
  dragMove(e) {
    const p = this.press;
    if (p.band) {
      const y = e.y + this.y;
      this.band = { x0: Math.min(p.x, e.x), y0: Math.min(p.y, y), x1: Math.max(p.x, e.x), y1: Math.max(p.y, y) };
      const hit = new Set(p.base);
      for (let i = 0; i < this.n; i++) {
        const c = this.cell(i), top = c.y + this.y;
        if (c.x <= this.band.x1 && c.x + this.tile >= this.band.x0 && top <= this.band.y1 && top + this.tile + TILE.label >= this.band.y0) hit.add(this.set.items[i].source);
      }
      this.chosen = hit;
      this.chrome();
      this.draw();
      return;
    }
    if (!this.drag) {
      if (Math.hypot(e.x - p.x, e.y - p.y) < 5 || !this.set.folder || !this.chosen.size) return;
      this.drag = { paths: this.chosenItems().map((it) => it.source) };
      this.v.ctx.setCursor("grabbing");
    }
    const target = this.folderAt(e.x, e.y, this.chosen);
    Object.assign(this.drag, { x: e.x, y: e.y, alt: e.alt, target });
    this.dropAt = target ? (target.crumb || target.i) : null;
    this.draw();
  }
  /** Files dragged from outside over the tab: the folder they'd go into. */
  dragOver(x, y) {
    const target = x == null || !this.set.folder ? null : this.folderAt(x, y);
    const at = target ? (target.crumb || target.i) : null;
    if (at !== this.dropAt) { this.dropAt = at; this.draw(); }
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
    const chosen = this.chosenItems();
    const it = chosen.length === 1 ? chosen[0] : null;
    const folder = !!this.set.folder;
    const count = folder ? (this.n === 1 ? t("1 item") : t("{n} items", { n: this.n })) : (this.n === 1 ? t("1 image") : t("{n} images", { n: this.n }));
    const bytes = chosen.reduce((sum, c) => sum + (c.size || 0), 0);
    const parts = it ? [`${this.index(it.source) + 1}/${this.n}`, it.name, it.kind === "folder" ? t("Folder") : it.size != null ? fmtSize(it.size) : "", it.modified ? fmtDate(it.modified) : ""]
      : chosen.length ? [t("{n} of {total} selected", { n: chosen.length, total: this.n }), bytes ? fmtSize(bytes) : ""] : [count];
    if (this.set.truncated) parts.push(t("the first {n} shown", { n: this.n }));
    if (!this.v.loading) this.v.ctx.setStatus(parts.filter(Boolean).join(" · "));
    tellAgent(this.v.ctx, folderContext(this));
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
      // The selected ones, the one under the pointer, a folder to drop on.
      const on = this.chosen.has(it.source), drop = this.dropAt === i;
      if (on || drop || i === this.hover) {
        g.save();
        g.globalAlpha = drop ? 0.32 : on ? 0.22 : 0.08;
        g.fillStyle = on || drop ? accent : fg;
        roundRect(g, x - 5, y - 5, ts + 10, ts + TILE.label + 6, 9);
        g.fill();
        if (drop) { g.globalAlpha = 0.9; g.strokeStyle = accent; g.lineWidth = 2; g.stroke(); }
        g.restore();
      }
      // Hidden, or cut (waiting to be pasted elsewhere): faded.
      const cut = clip && clip.op === "cut" && clip.paths.includes(it.source);
      if (it.hidden || cut) g.globalAlpha = cut ? 0.4 : 0.55;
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
      g.fillStyle = on ? fg : dim;
      g.font = `${on ? 600 : 400} 11.5px -apple-system, system-ui, sans-serif`;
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
    // The selection box being drawn.
    if (this.band) {
      const b = this.band;
      g.save();
      g.fillStyle = accent;
      g.globalAlpha = 0.12;
      g.fillRect(b.x0, b.y0 - this.y, b.x1 - b.x0, b.y1 - b.y0);
      g.globalAlpha = 0.7;
      g.strokeStyle = accent;
      g.lineWidth = 1;
      g.strokeRect(b.x0 + 0.5, b.y0 - this.y + 0.5, b.x1 - b.x0, b.y1 - b.y0);
      g.restore();
    }
    g.restore();
    this.paintBar(g, theme, fg, dim, accent);
    if (this.drag && this.drag.x != null) this.paintDrag(g, theme, fg, accent);
    if (this.info) this.paintInfo(g, theme, fg, dim, accent);
  }

  /** What's being dragged, by the pointer: how many, and copy (⌥) or move. */
  paintDrag(g, theme, fg, accent) {
    const d = this.drag;
    const first = nameOf(d.paths[0]);
    const label = d.paths.length > 1 ? t("{n} items", { n: d.paths.length }) : first;
    const verb = d.target ? (d.alt ? t("Copy to {folder}", { folder: nameOf(d.target.path) || "/" }) : t("Move to {folder}", { folder: nameOf(d.target.path) || "/" })) : "";
    g.save();
    g.font = "600 12px -apple-system, system-ui, sans-serif";
    const text = ellipsize(g, verb ? `${label}  →  ${verb}` : label, 320);
    const w = g.measureText(text).width + 20, h = 24;
    const x = Math.min(this.v.w - w - 4, d.x + 14), y = Math.min(this.v.h - h - 4, d.y + 12);
    g.globalAlpha = 0.95;
    g.fillStyle = theme.dark ? "#2b2c33" : "#ffffff";
    roundRect(g, x, y, w, h, 7);
    g.fill();
    g.strokeStyle = d.target ? accent : theme.dark ? "rgba(255,255,255,0.18)" : "rgba(0,0,0,0.15)";
    g.lineWidth = 1;
    g.stroke();
    g.fillStyle = fg;
    g.textAlign = "left";
    g.textBaseline = "middle";
    g.fillText(text, x + 10, y + h / 2 + 0.5);
    g.restore();
  }

  /** Get Info's panel, at the top right: { title, item, rows: [[label, value]] }. */
  paintInfo(g, theme, fg, dim, accent) {
    const inf = this.info;
    const { w, h } = this.v;
    const pw = Math.min(340, w - 24), x = w - pw - 12, y = BAR + 10;
    const lw = 92, vw = pw - lw - 28;
    g.save();
    g.font = "400 12px -apple-system, system-ui, sans-serif";
    const rows = inf.rows.map(([k, v]) => ({ k, lines: wrapAny(g, String(v), vw).slice(0, 4) }));
    const head = 64;
    const ph = Math.min(h - y - 10, head + rows.reduce((sum, r) => sum + r.lines.length * 17 + 6, 0) + 12);
    inf.rect = { x, y, w: pw, h: ph };
    inf.close = { x: x + pw - 28, y: y + 6, w: 22, h: 22 };
    g.shadowColor = "rgba(0,0,0,0.3)";
    g.shadowBlur = 18;
    g.shadowOffsetY = 4;
    g.fillStyle = theme.dark ? "#25262c" : "#ffffff";
    roundRect(g, x, y, pw, ph, 10);
    g.fill();
    g.shadowColor = "transparent";
    g.strokeStyle = theme.dark ? "rgba(255,255,255,0.1)" : "rgba(0,0,0,0.1)";
    g.lineWidth = 1;
    g.stroke();
    g.beginPath();
    g.rect(x, y, pw, ph);
    g.clip();
    if (inf.item) drawIcon(g, inf.item, x + 12, y + 10, 44, theme);
    g.textAlign = "left";
    g.textBaseline = "middle";
    g.fillStyle = fg;
    g.font = "600 13.5px -apple-system, system-ui, sans-serif";
    g.fillText(ellipsize(g, inf.title, pw - 100), x + 66, y + 24);
    g.fillStyle = dim;
    g.font = "400 12px -apple-system, system-ui, sans-serif";
    g.fillText(ellipsize(g, inf.sub || "", pw - 100), x + 66, y + 42);
    g.fillText("✕", inf.close.x + 6, inf.close.y + 11);
    g.fillStyle = theme.dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)";
    g.fillRect(x + 12, y + head - 4, pw - 24, 1);
    let ry = y + head + 8;
    for (const r of rows) {
      g.textAlign = "right";
      g.fillStyle = dim;
      g.fillText(r.k, x + 12 + lw - 8, ry);
      g.textAlign = "left";
      g.fillStyle = fg;
      r.lines.forEach((l, i) => g.fillText(l, x + 12 + lw + 4, ry + i * 17));
      ry += r.lines.length * 17 + 6;
    }
    g.restore();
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
      g.fillStyle = last ? fg : this.hoverCrumb === i || this.dropAt === c.path ? accent : dim;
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

/** Tell the agent beside the tab what it shows (in English: it's for the
 *  agent, not for you), when that changed. */
function tellAgent(ctx, text) {
  if (ctx.told === text || typeof ctx.setContext !== "function") return;
  ctx.told = text;
  ctx.setContext(text);
}

/** What a File Browser shows, for the agent: the folder and what's selected. */
function folderContext(b) {
  const lines = [];
  if (b.set.folder) {
    const notes = [b.n === 1 ? "1 item" : `${b.n} items`];
    if (b.set.truncated) notes.push("only the first ones listed");
    if (!prefs.hidden) notes.push("hidden files not shown");
    lines.push(`The File Browser shows the folder ${b.set.folder} (${notes.join(", ")}).`);
  } else lines.push(`The File Browser shows ${b.n} images from the web.`);
  const chosen = b.chosenItems();
  if (!chosen.length) lines.push("Nothing is selected in it.");
  else {
    lines.push(`Selected in it (${chosen.length}):`);
    for (const it of chosen.slice(0, 40)) lines.push(`- ${it.source}${it.kind === "folder" ? " (folder)" : it.size != null ? ` (${it.size} bytes)` : ""}`);
    if (chosen.length > 40) lines.push(`- … and ${chosen.length - 40} more`);
  }
  return lines.join("\n");
}

/** What a file is, for Get Info. */
function kindOf(i) {
  if (i.kind === "folder") return /\.app$/i.test(i.name) ? t("Application") : t("Folder");
  if (i.kind === "link") return t("Link (it points nowhere)");
  const ext = extOf(i.name);
  return ext ? t("{ext} file", { ext: ext.toUpperCase() }) : t("File");
}

/** Get Info's panel for what paw.files.info said ({ title, sub, item, rows }). */
function infoPanel(infos, count, item) {
  const atLeast = (i, text) => (i.partial ? t("at least {size}", { size: text }) : text);
  if (!infos.length) return { title: item ? item.name : t("{n} items", { n: count }), sub: t("Couldn't read it"), item, rows: [] };
  if (count === 1) {
    const i = infos[0];
    const rows = [[t("Kind"), kindOf(i)]];
    rows.push([t("Size"), i.kind === "folder"
      ? atLeast(i, t("{size} in {n} items", { size: fmtSize(i.size), n: i.items.toLocaleString(LOCALE) }))
      : i.size < 1024 ? fmtSize(i.size) : `${fmtSize(i.size)} (${i.size.toLocaleString(LOCALE)} B)`]);
    rows.push([t("Where"), dirname(i.path)]);
    if (i.created) rows.push([t("Created"), fmtDate(i.created)]);
    if (i.modified) rows.push([t("Modified"), fmtDate(i.modified)]);
    if (i.mode) rows.push([t("Permissions"), i.readonly ? `${i.mode} · ${t("read only")}` : i.mode]);
    if (i.link) rows.push([t("Points to"), i.link]);
    if (i.hidden) rows.push([t("Hidden"), t("Yes")]);
    return { title: i.name || "/", sub: kindOf(i), item: item || { kind: i.kind === "folder" ? "folder" : "file", name: i.name, source: i.path }, rows };
  }
  const size = infos.reduce((sum, i) => sum + i.size, 0);
  const partial = infos.some((i) => i.partial) || infos.length < count;
  const folders = infos.filter((i) => i.kind === "folder").length;
  const dirs = new Set(infos.map((i) => dirname(i.path)));
  return {
    title: t("{n} items", { n: count }), sub: atLeast({ partial }, fmtSize(size)), item: null,
    rows: [
      [t("Kind"), t("Folders: {folders} · Files: {files}", { folders, files: infos.length - folders })],
      [t("Size"), atLeast({ partial }, fmtSize(size))],
      [t("Where"), dirs.size === 1 ? [...dirs][0] : t("several folders")],
    ],
  };
}

/** Lines of at most `max` px, broken at spaces and after slashes (a path), or anywhere. */
function wrapAny(g, text, max) {
  const out = [];
  let line = "";
  for (let tok of String(text).match(/[^\s/]*\/|\S+|\s+/g) || [""]) {
    if (line && g.measureText(line + tok).width > max) { out.push(line.trimEnd()); line = tok.trimStart(); } else line += tok;
    while (g.measureText(line).width > max && line.length > 1) {
      let n = line.length - 1;
      while (n > 1 && g.measureText(line.slice(0, n)).width > max) n--;
      out.push(line.slice(0, n));
      line = line.slice(n);
    }
  }
  if (line.trim() || !out.length) out.push(line.trim());
  return out;
}

// Paw's /open hands it folders (and lists of web images) and images, each to
// its own kind of tab. Neither has a prompt: what they show comes from /open,
// from clicks in the browser, and from files dropped on them.
paw.tab(KEY, { label: t("File Browser"), folders: true, prompt: false }, (ctx) => new FolderTab(ctx));
paw.tab("image", { label: t("Image"), files: ["image/*"], prompt: false, menu: false }, (ctx) => new Viewer(ctx));
