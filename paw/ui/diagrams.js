// ---------- diagrams ----------
// A ```mermaid block in a reply is drawn as a diagram, in the colours of the
// theme Paw shows, and drawn again when the theme changes. Mermaid (5 MB) is
// loaded the first time a reply has one. A diagram that doesn't parse stays
// code. Mermaid runs in strict mode, its SVG goes through DOMPurify, and a
// diagram can't change the theme or CSS, so like the rest of a reply it
// can't load anything.
(function () {
  const SEL = "pre > code.language-mermaid";
  const FONT = '-apple-system, BlinkMacSystemFont, "Helvetica Neue", sans-serif';
  let lib = null;          // Promise of window.mermaid
  let queue = Promise.resolve();
  let seq = 0;
  let theme = null;        // the theme diagrams are drawn in
  let themeKey = "";
  let configured = "";     // the theme Mermaid was last set up for

  function load() {
    lib ??= new Promise((ok, fail) => {
      const s = document.createElement("script");
      s.src = "vendor/mermaid.min.js";
      s.onload = () => (window.mermaid ? ok(window.mermaid) : fail(new Error("mermaid")));
      s.onerror = () => { lib = null; fail(new Error("mermaid")); };
      document.head.appendChild(s);
    });
    return lib;
  }

  /** Mermaid's colours from a Paw theme. */
  function themeVariables(t) {
    const { mix } = PawThemes;
    const dark = t.appearance === "dark";
    const bg = t.background, fg = t.foreground, accent = t.cursor, p = t.palette;
    const box = mix(bg, accent, dark ? 0.16 : 0.1);
    const border = mix(accent, bg, dark ? 0.35 : 0.25);
    const line = mix(fg, bg, 0.4);
    const soft = mix(bg, fg, dark ? 0.06 : 0.04);
    const series = [4, 2, 3, 5, 6, 1, 12, 10, 11, 13, 14, 9].map((i) => p[i]);
    const v = {
      darkMode: dark, background: bg, fontFamily: FONT, fontSize: "14px",
      primaryColor: box, primaryTextColor: fg, primaryBorderColor: border,
      secondaryColor: mix(bg, p[5], dark ? 0.16 : 0.1), secondaryTextColor: fg, secondaryBorderColor: mix(p[5], bg, 0.3),
      tertiaryColor: soft, tertiaryTextColor: fg, tertiaryBorderColor: mix(fg, bg, 0.7),
      mainBkg: box, nodeBorder: border, nodeTextColor: fg, textColor: fg, titleColor: fg,
      lineColor: line, defaultLinkColor: line, arrowheadColor: line,
      edgeLabelBackground: bg, clusterBkg: soft, clusterBorder: mix(fg, bg, 0.7),
      noteBkgColor: mix(bg, p[3], dark ? 0.18 : 0.14), noteTextColor: fg, noteBorderColor: mix(p[3], bg, 0.35),
      actorBkg: box, actorBorder: border, actorTextColor: fg, actorLineColor: line,
      signalColor: fg, signalTextColor: fg, labelBoxBkgColor: box, labelBoxBorderColor: border, labelTextColor: fg,
      loopTextColor: fg, activationBkgColor: soft, activationBorderColor: border, sequenceNumberColor: bg,
      classText: fg, labelColor: fg, altBackground: soft,
      pieTitleTextColor: fg, pieSectionTextColor: bg, pieLegendTextColor: fg, pieStrokeColor: bg, pieOuterStrokeColor: line,
      quadrant1Fill: soft, quadrant2Fill: soft, quadrant3Fill: soft, quadrant4Fill: soft,
      quadrantPointFill: accent, quadrantTitleFill: fg, quadrantXAxisTextFill: fg, quadrantYAxisTextFill: fg,
      quadrantInternalBorderStrokeFill: line, quadrantExternalBorderStrokeFill: line,
      critBkgColor: p[1], critBorderColor: p[1], doneTaskBkgColor: mix(bg, p[2], 0.5), doneTaskBorderColor: p[2],
      taskBkgColor: box, taskBorderColor: border, taskTextColor: fg, taskTextOutsideColor: fg, taskTextLightColor: fg,
      activeTaskBkgColor: mix(bg, accent, 0.3), activeTaskBorderColor: accent, sectionBkgColor: soft, sectionBkgColor2: bg,
      gridColor: mix(fg, bg, 0.8), todayLineColor: p[1],
      git0: p[4], git1: p[2], git2: p[3], git3: p[5], git4: p[6], git5: p[1], git6: p[12], git7: p[10],
      commitLabelColor: fg, commitLabelBackground: soft, tagLabelColor: fg, tagLabelBackground: soft, tagLabelBorder: border,
    };
    series.forEach((c, i) => {
      v[`pie${i + 1}`] = c;
      v[`cScale${i}`] = c;
      v[`cScaleLabel${i}`] = bg;
    });
    return v;
  }

  function configure(m) {
    if (configured === themeKey) return;
    configured = themeKey;
    m.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      suppressErrorRendering: true,
      theme: "base",
      themeVariables: themeVariables(theme),
      fontFamily: FONT,
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      // A diagram's own %%{init}%% can't change these.
      secure: ["secure", "securityLevel", "startOnLoad", "maxTextSize", "suppressErrorRendering", "maxEdges",
        "theme", "themeVariables", "themeCSS", "darkMode", "fontFamily", "htmlLabels"],
    });
  }

  /** Mermaid's SVG with anything that could run or fetch taken out. */
  function clean(svg) {
    const out = DOMPurify.sanitize(svg, {
      USE_PROFILES: { svg: true, svgFilters: true, html: true },
      ADD_TAGS: ["style"],
      FORBID_TAGS: ["image", "img", "use", "script", "iframe", "video", "audio", "picture", "source", "form", "input", "button", "textarea", "select"],
      FORBID_ATTR: ["srcset", "ping", "background", "poster"],
    });
    // Markers point inside the SVG (url(#…)); any other url() or @import goes.
    return out.replace(/@import[^;]*;?/gi, "").replace(/url\(\s*(['"]?)(?!#)[^)]*\)/gi, "none");
  }

  async function render(src) {
    const m = await load();
    configure(m);
    const id = `paw-diagram-${++seq}`;
    try {
      const { svg } = await m.render(id, src);
      return clean(svg);
    } finally {
      // Mermaid measures in a scratch element; it can be left behind on an error.
      document.getElementById(id)?.remove();
      document.getElementById(`d${id}`)?.remove();
    }
  }

  const bar = () =>
    `<div class="diagram-bar"><button type="button" data-diagram="source">${tx("Source")}</button><button type="button" data-diagram="copy">${tx("Copy")}</button></div>`;

  /** Draw one code block; it stays as it is if it doesn't parse. */
  async function draw(code) {
    const pre = code.parentElement;
    if (!pre?.isConnected) return;
    let svg;
    try { svg = await render(code.textContent); } catch { return; }
    if (!pre.isConnected) return;
    const box = document.createElement("div");
    box.className = "diagram";
    box.innerHTML = `<div class="diagram-svg">${svg}</div>${bar()}`;
    pre.replaceWith(box);
    box.appendChild(pre); // the source, shown by the Source button
  }

  /** Draw a diagram again (the theme changed). */
  async function redraw(box) {
    const code = box.querySelector(SEL);
    if (!code || !box.isConnected) return;
    let svg;
    try { svg = await render(code.textContent); } catch { return; }
    const host = box.querySelector(".diagram-svg");
    if (host) host.innerHTML = svg;
  }

  const enqueue = (fn) => (queue = queue.then(fn).catch(() => {}));

  let scheduled = false;
  function scan() {
    scheduled = false;
    for (const code of document.querySelectorAll(SEL)) {
      // Text still being written is drawn once the reply is done.
      if (code.dataset.diagram || code.closest(".partial, .diagram")) continue;
      code.dataset.diagram = "1";
      enqueue(() => draw(code));
    }
  }
  function schedule() {
    if (scheduled) return;
    scheduled = true;
    // Not requestAnimationFrame: it doesn't run while the window is hidden.
    setTimeout(scan, 50);
  }

  new MutationObserver((muts) => {
    for (const m of muts)
      for (const n of m.addedNodes)
        if (n.nodeType === 1 && (n.matches(SEL) || n.querySelector(SEL))) return schedule();
  }).observe(document.documentElement, { childList: true, subtree: true });

  document.addEventListener("click", (e) => {
    const btn = e.target.closest?.("[data-diagram]");
    if (!btn) return;
    const box = btn.closest(".diagram");
    if (!box) return;
    if (btn.dataset.diagram === "source") {
      const on = box.classList.toggle("src");
      btn.textContent = on ? tx("Diagram") : tx("Source");
    } else {
      navigator.clipboard.writeText(box.querySelector(SEL)?.textContent ?? "").catch(() => {});
      btn.textContent = tx("Copied");
      setTimeout(() => (btn.textContent = tx("Copy")), 1200);
    }
  });

  window.PawDiagrams = {
    /** The theme diagrams are drawn in; drawn ones follow a change. */
    setTheme(t) {
      const key = t && JSON.stringify([t.appearance, t.background, t.foreground, t.cursor, t.palette]);
      if (!key || key === themeKey) return;
      const first = !theme;
      theme = t;
      themeKey = key;
      if (first || !lib) return;
      for (const box of document.querySelectorAll(".diagram")) enqueue(() => redraw(box));
    },
  };

  PawDiagrams.setTheme(PawThemes.activeTheme({}).theme);
})();
