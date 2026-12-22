// Fonts the page can draw with. WebKit shows web pages (and so Paw's
// windows) only the fonts macOS comes with, not ones installed in
// ~/Library/Fonts or /Library/Fonts: those are loaded from their files
// (src-tauri/src/fonts.rs › font_faces) and added to the page.
"use strict";
window.PawFonts = (() => {
  const loaded = new Map(); // family → Promise<boolean>
  let ctx = null;

  /** Can the page draw `name`? A font it can't renders like the fallback, in a mono and a serif setting. */
  function available(name) {
    ctx ??= document.createElement("canvas").getContext("2d");
    const w = (f) => { ctx.font = `40px ${f}`; return ctx.measureText("mmmmmmmmmlli10OO@@%").width; };
    const q = `"${String(name).replace(/["\\]/g, "")}"`;
    return ["monospace", "serif"].some((base) => w(`${q}, ${base}`) !== w(base));
  }

  function bytes(b64) {
    const s = atob(b64);
    const out = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
    return out.buffer;
  }

  /** Make `name` drawable here, loading its files when the page can't see it.
   *  Resolves true once it can be drawn, false when it can't (not installed). */
  function ensure(name) {
    name = String(name ?? "").trim();
    if (!name) return Promise.resolve(true);
    if (available(name)) return Promise.resolve(true);
    if (!loaded.has(name)) {
      const invoke = window.__TAURI__?.core?.invoke;
      loaded.set(name, (async () => {
        if (!invoke) return false;
        const faces = await invoke("font_faces", { family: name }).catch(() => []);
        let any = false;
        for (const f of faces) {
          try {
            const face = new FontFace(name, bytes(f.data), { weight: f.weight, style: f.style });
            await face.load();
            document.fonts.add(face);
            any = true;
          } catch { /* a file the page can't read */ }
        }
        return any && available(name);
      })());
    }
    return loaded.get(name);
  }

  return { available, ensure };
})();
