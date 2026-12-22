// The dragged tab's text and colors, as the window it came from sent them.
"use strict";
(() => {
  const q = new URLSearchParams(location.search);
  const box = document.querySelector(".ghost");
  box.querySelector(".label").textContent = q.get("label") ?? "";
  if (q.get("bg")) box.style.background = q.get("bg");
  if (q.get("fg")) box.style.color = q.get("fg");
  if (q.get("font")) box.style.font = q.get("font");
  const dot = box.querySelector(".dot");
  if (q.get("dot")) dot.style.background = q.get("dot");
  else dot.remove();
})();
