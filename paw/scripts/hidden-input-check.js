#!/usr/bin/env node
// Checks the prompt's hidden input (ui/app.js): while a running command has
// the terminal's echo off (a password), the tab is marked secret, so the
// prompt shows nothing of what's typed and its draft isn't kept; when echo
// comes back on, or the command isn't one that's asked, it isn't. It runs the
// window's own code on a stand-in for the rest of Paw.
//
//   node paw/scripts/hidden-input-check.js
"use strict";
const fs = require("fs");
const path = require("path");
const src = fs.readFileSync(path.join(__dirname, "..", "ui", "app.js"), "utf8");
const from = src.indexOf("// ---------- hidden input ----------");
const code = src.slice(from, src.indexOf("setInterval(", from));
let echo = true, asked = 0, drawn = 0;
const env = {
  invoke: async (cmd) => { if (cmd !== "shell_echo") throw new Error(cmd); asked++; return echo; },
  inPane: (S, fn) => fn(), renderHeader: () => drawn++, renderBackdrop: () => {},
};
const checkEcho = new Function(...Object.keys(env), `${code}; return checkEcho;`)(...Object.values(env));

let failed = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failed++; };
(async () => {
  const S = { shellBusy: true, shell: 3, raw: false };
  await checkEcho(S);
  ok(!S.secret, "a question (echo on): what's typed shows");
  echo = false;
  await checkEcho(S);
  ok(S.secret === true && drawn === 1, "a password (echo off): the prompt hides it and is drawn again");
  await checkEcho(S);
  ok(drawn === 1, "nothing is drawn again while it stays hidden");
  echo = true;
  await checkEcho(S);
  ok(S.secret === false, "echo back on: what's typed shows again");
  echo = false;
  const n = asked;
  for (const T of [{ shellBusy: false, shell: 3 }, { shellBusy: true, shell: 3, raw: true }, { shellBusy: true, shell: null }]) {
    await checkEcho(T);
    ok(!T.secret, `not asked for ${JSON.stringify(T)}`);
  }
  ok(asked === n, "the shell isn't asked when no line-mode command runs");
  // The draft rule where tabs are left (select, focusPane): a hidden one isn't kept.
  const keeps = [...src.matchAll(/prev\.draft = (.*?);/g)].map((m) => m[1]);
  ok(keeps.length >= 2 && keeps.every((k) => k.startsWith("prev.secret ? \"\" :")), "a hidden prompt's text isn't kept as the tab's draft");
  // Lines typed for a running command stay out of history.
  ok(/const forRunning = feedsCommand\(S\) && !text\.startsWith\("\/"\);\s*if \(!forRunning/.test(src), "input for a running command stays out of history");
  // "Back to prompt" while ssh runs on: nothing typed in the prompt is for it.
  const rules = src.slice(src.indexOf("const termShown ="), src.indexOf("\n", src.indexOf("const feedsCommand =")));
  const { termShown, termAway, feedsCommand } = new Function(`${rules}; return { termShown, termAway, feedsCommand };`)();
  const ssh = { shellBusy: true, shell: 3, raw: true };
  ok(termShown(ssh) && !termAway(ssh), "ssh runs: its terminal is shown");
  ssh.termAway = true;
  ok(!termShown(ssh) && termAway(ssh) && !feedsCommand(ssh), "put away: the prompt isn't input for ssh");
  await checkEcho(ssh);
  ok(!ssh.secret, "put away: ssh's echo off doesn't hide the prompt");
  ok(feedsCommand({ shellBusy: true }) && !feedsCommand({ shellBusy: false }), "a plain running command still gets what's typed");
  console.log(failed ? `${failed} failed` : "all passed");
  process.exit(failed ? 1 : 0);
})();
