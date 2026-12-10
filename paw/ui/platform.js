// What differs between macOS and Linux in the window. Loaded first, by every
// page (before i18n.js).
//
// On Linux, Ctrl does what ⌘ does on macOS: Paw's ⌘ shortcuts are Ctrl ones
// there, its ⌃⌘ and ⌥⌘ ones Ctrl+Alt, and ⌘W (close tab) Ctrl+Shift+W, as
// Ctrl+W deletes a word in the prompt (platform.rs › key does the same for
// the menu). Text that names macOS keys (⌘T, ⇧⌘Z) is shown with Linux's.
"use strict";

/* exported IS_MAC, primaryKey, otherKey, keyForPlatform, keyText, platformDom */

const IS_MAC = /Mac/i.test(navigator.platform || navigator.userAgent || "");
document.documentElement.classList.add(IS_MAC ? "mac" : "linux");

/** The shortcut key: ⌘ on macOS, Ctrl on Linux. */
const primaryKey = (e) => (IS_MAC ? e.metaKey : e.ctrlKey);
/** The other one: ⌃ on macOS, Super on Linux. */
const otherKey = (e) => (IS_MAC ? e.ctrlKey : e.metaKey);

/** A shortcut as macOS writes it ("Shift+Cmd+D"), as this platform takes it. */
function keyForPlatform(combo) {
  if (IS_MAC) return combo;
  const parts = String(combo).split("+");
  const key = parts.pop();
  if (!parts.includes("Cmd")) return combo;
  const alt = parts.includes("Alt") || parts.includes("Ctrl");
  const shift = parts.includes("Shift") || (parts.length === 1 && key === "W");
  return ["Ctrl", alt && "Alt", shift && "Shift", key].filter(Boolean).join("+");
}

const MAC_GLYPH_MODS = { "⌃": "Ctrl", "⌥": "Alt", "⇧": "Shift", "⌘": "Cmd" };
// Alone (not before a key): what each stands for on Linux.
const LINUX_LONE = { "⌘": "Ctrl", "⌃": "Super", "⌥": "Alt", "⇧": "Shift" };

/** Text with macOS's key glyphs (⌘T, ⇧⌘Z, ⌘⌥ arrows) in Linux's words. */
function keyText(s) {
  if (IS_MAC || typeof s !== "string" || !/[⌘⌃⌥⇧]/.test(s)) return s;
  return s.replace(/([⌃⌥⇧⌘]+)(Tab|Enter|Space|[A-Z0-9]|,(?! )|[.=+−[\]`↑↓←→]|-(?![a-z]))?/g, (m, mods, key) => {
    const names = [...mods].map((g) => MAC_GLYPH_MODS[g]);
    if (!key) {
      if (names.length === 1) return LINUX_LONE[mods];
      return keyForPlatform([...names, "X"].join("+")).replace(/\+X$/, "");
    }
    // ("+" as the key can't go through the "+"-joined form.)
    if (key === "+") return keyForPlatform([...names, "X"].join("+")).replace(/X$/, "+");
    return keyForPlatform([...names, key].join("+"));
  });
}

/** A page's static text and tooltips with Linux's keys (after it's translated). */
function platformDom(root = document.body) {
  if (IS_MAC || !root) return;
  const skip = "script, style, textarea, .output, .xterm, .tk-md, .tk-pre";
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    if (/[⌘⌃⌥⇧]/.test(n.nodeValue) && !n.parentElement?.closest(skip)) n.nodeValue = keyText(n.nodeValue);
  }
  for (const el of root.querySelectorAll("[title], [placeholder], [aria-label]")) {
    for (const a of ["title", "placeholder", "aria-label"]) {
      const v = el.getAttribute(a);
      if (v && /[⌘⌃⌥⇧]/.test(v)) el.setAttribute(a, keyText(v));
    }
  }
}
