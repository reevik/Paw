#!/usr/bin/env node
// Checks which nodes a factory's board draws (ui/factories.js): a run you
// started or picked is shown as it was, and once the factory's file changes
// (you asked an agent for another node) the board shows the file again. It
// runs the window's own code on a stand-in for the rest of Paw.
//
//   node paw/scripts/factory-view-check.js
"use strict";
const fs = require("fs");
const path = require("path");
const src = fs.readFileSync(path.join(__dirname, "..", "ui", "factories.js"), "utf8");
/** A function (or const) of the file, by its first words. */
const part = (start) => {
  const i = src.indexOf(`\n${start}`);
  if (i < 0) throw new Error(`not found: ${start}`);
  return src.slice(i, start.startsWith("function") ? src.indexOf("\n}\n", i) + 3 : src.indexOf(";\n", i) + 2);
};
const sessions = new Map();
const factoryState = { list: [], runs: new Map() };
let saves = 0;
const env = {
  sessions, factoryState, elsewhere: { runsAs: (id) => id }, saveWorkspaceSoon: () => saves++, tx: (s) => s,
  waitOf: () => null, loopRegion: () => [], isElsewhere: () => false, nodePolicy: () => ({ enabled: false }), layoutOf: (S) => S.layout, fitFree() {},
};
const parts = ["const factoryById", "const runsOf", "const sameShape", "const AS_IN_FILE", "function followFiles", "function factoryPlan", "function placeNodes"];
const { followFiles, factoryPlan, placeNodes } = new Function(...Object.keys(env), `${parts.map(part).join("\n")}; return { followFiles, factoryPlan, placeNodes };`)(...Object.values(env));

let failed = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failed++; };
const def = (...ids) => ({ name: "Greeter", nodes: ids.map((id, i) => ({ id, needs: i ? [ids[i - 1]] : [] })) });
const file = (modified, ...ids) => { factoryState.list = [{ id: "greeter", modified, factory: def(...ids) }]; followFiles(); };
const run = (id, state, started_at, ...ids) => factoryState.runs.set(id, { id, factory: "greeter", state, started_at, def: def(...ids), nodes: ids.map((n) => ({ id: n, state: "done" })) });
const S = { factory: { id: "greeter", run: null, selected: null } };
sessions.set(1, S);
const drawn = () => factoryPlan(S).steps.map((s) => s.id).join(",");

file(100, "plan", "code");
ok(drawn() === "plan,code", "no run: the file's nodes");
file(110, "plan", "code", "check");
ok(drawn() === "plan,code,check", "a node added: it's drawn");

// Run a task: the tab stays on that run, also after it has ended.
run("r1", "running", 200, "plan", "code", "check");
S.factory.run = "r1";
followFiles();
run("r1", "done", 200, "plan", "code", "check");
followFiles();
ok(S.factory.run === "r1", "the run has ended: still shown");
file(300, "plan", "read-secret", "code", "check");
ok(S.factory.run === null && drawn() === "plan,read-secret,code,check", "then the file changes: the new node is drawn");
const n = saves;
followFiles();
ok(saves === n, "nothing changed: nothing is saved");

// A tab from before Paw kept when it last saw the file.
S.factory = { id: "greeter", run: "r1", selected: null };
followFiles();
ok(S.factory.run === null, "an old tab on a run from before the file's change: the file's nodes");
S.factory.run = "r1";
followFiles();
ok(S.factory.run === "r1" && drawn() === "plan,code,check", "a run picked from the list: that run's nodes");

// The file changes while a run is going.
run("r2", "running", 400, "plan", "read-secret", "code", "check");
S.factory.run = "r2";
file(500, "plan", "check");
ok(S.factory.run === "r2" && drawn() === "plan,read-secret,code,check", "a run is going: it's shown as it started");
S.factory.run = "file";
ok(drawn() === "plan,check" && !factoryPlan(S).run, "Show the new nodes: the file's");
run("r2", "done", 400, "plan", "read-secret", "code", "check");
ok(drawn() === "plan,check", "and still after the run has ended");

// Boxes you moved keep their place; a node added since isn't drawn on one.
const box = (id, left, top) => ({ dataset: { step: id }, style: {}, offsetWidth: 100, offsetHeight: 40, getBoundingClientRect: () => ({ left, top }) });
const boxes = [box("plan", 0, 0), box("new", 150, 0), box("code", 300, 0)];
const zoom = { dataset: {}, classList: { add() {} }, getBoundingClientRect: () => ({ left: 0, top: 0 }), appendChild() {}, querySelectorAll: (q) => (q.includes("tk-node") ? boxes : []) };
placeNodes(zoom, { factory: {}, layout: { nodes: { plan: { x: 0, y: 0 }, code: { x: 160, y: 10 } } } });
ok(boxes[2].style.left === "160px" && boxes[2].style.top === "10px", "a box you moved stays there");
ok(boxes[1].style.left === "150px" && parseFloat(boxes[1].style.top) >= 50, "a new box goes beside it, not on it");

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
