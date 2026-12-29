// Builds the Kubernetes plugin's YAML editor: one script (../yaml.js) and the licenses of
// everything bundled in it (../LICENSES.txt).
import { build } from "esbuild";
import fs from "fs";
import path from "path";

const out = await build({
  entryPoints: ["yaml.js"],
  bundle: true,
  format: "iife",
  minify: true,
  target: "safari16",
  legalComments: "none",
  metafile: true,
  outfile: "../yaml.js",
  banner: { js: "// The YAML editor of Paw's Kubernetes plugin, built from plugins/kubernetes/src (npm run build). CodeMirror 6 and Lezer: MIT, see LICENSES.txt." },
});

// The packages bundled, and their licenses.
const pkgs = new Map();
for (const file of Object.keys(out.metafile.inputs)) {
  const m = file.match(/node_modules\/((?:@[^/]+\/)?[^/]+)\//);
  if (!m || pkgs.has(m[1])) continue;
  const dir = path.join("node_modules", m[1]);
  const meta = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
  const lic = fs.readdirSync(dir).find((f) => /^licen[cs]e/i.test(f));
  pkgs.set(m[1], { version: meta.version, license: meta.license, text: lic ? fs.readFileSync(path.join(dir, lic), "utf8").trim() : "" });
}
const parts = [...pkgs].sort(([a], [b]) => a.localeCompare(b)).map(([name, p]) => `${name} ${p.version} (${p.license})\n\n${p.text}`);
fs.writeFileSync("../LICENSES.txt", `The Kubernetes plugin bundles these packages:\n\n${parts.join("\n\n" + "-".repeat(72) + "\n\n")}\n`);
const size = fs.statSync("../yaml.js").size;
console.log(`yaml.js: ${(size / 1024).toFixed(0)} KB, ${pkgs.size} packages`);
