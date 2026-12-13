// Packs the built web demo (after ./build-web-demo.sh) for Traybay's build
// page, into the folder named on the command line (default `dist`):
//
//   pkg/                         the wasm (after wasm-opt -Oz) and its JS glue
//   poster-light.png, -dark.png  the CI golden of the hub, shown until the
//                                demo runs and when it cannot
//   demo.json                    version, sizes, functions, scenes, looks
//   notices/                     Slint's attribution note and badges, Inter's
//                                SIL Open Font License 1.1
//
// It publishes nothing: the release job uploads the folder as a workflow
// artifact (D62).
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const DEMO = fileURLToPath(new URL("..", import.meta.url));
const ROOT = join(DEMO, "..");
const out = resolve(process.argv[2] ?? "dist");
// The build to pack: www/pkg, or the folder DEMO_PKG names.
const pkg = resolve(process.env.DEMO_PKG ?? join(DEMO, "www", "pkg"));

/** Traybay's version: `[workspace.package]` in the root Cargo.toml. */
function traybayVersion() {
  const text = readFileSync(join(ROOT, "Cargo.toml"), "utf8");
  const section = text.split(/^\[/m).find((s) => s.startsWith("workspace.package]"));
  const m = section?.match(/^version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error("no [workspace.package] version in Cargo.toml");
  return m[1];
}

/** A crate's version in a Cargo.lock. */
function locked(lock, name) {
  const m = readFileSync(lock, "utf8").match(new RegExp(`\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]+)"`));
  if (!m) throw new Error(`no ${name} in ${lock}`);
  return m[1];
}

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)],
  );
}

if (!statSync(join(pkg, "traybay_web_demo_bg.wasm"), { throwIfNoEntry: false })) {
  throw new Error("no www/pkg: run ./build-web-demo.sh first");
}

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "notices"), { recursive: true });
cpSync(pkg, join(out, "pkg"), { recursive: true });

// The poster: the hub as the CI golden pictures draw it (busy sample).
const goldens = join(ROOT, "native", "tests", "goldens", "view-hub");
for (const look of ["light", "dark"]) {
  cpSync(join(goldens, `busy-${look}.png`), join(out, `poster-${look}.png`));
}

// Notices.
cpSync(join(ROOT, "native", "tests", "fonts", "OFL.txt"), join(out, "notices", "Inter-OFL.txt"));
for (const look of ["light", "dark"]) {
  // Slint's badge files, unchanged (CC-BY-ND-4.0): scale them, never edit.
  const name = `MadeWithSlint-logo-${look}.svg`;
  cpSync(join(ROOT, "docs", "media", "slint", name), join(out, "notices", name));
}
const slint = locked(join(DEMO, "Cargo.lock"), "slint");
writeFileSync(
  join(out, "notices", "SLINT.md"),
  `# Made with Slint

This demo is Traybay's window built with [Slint](https://slint.dev) ${slint}, used under the Slint Royalty-free Desktop, Mobile, and Web Applications License v2.0 (<https://slint.dev/terms-and-conditions#royalty-free>).
Its attribution condition (section 2, option b) asks for the #MadeWithSlint badge on the page, where a visitor easily finds it.
The badge files here are Slint's own, unchanged (\`MadeWithSlint-logo-light.svg\` and \`MadeWithSlint-logo-dark.svg\`, from <https://github.com/slint-ui/slint/tree/master/logo>), licensed CC-BY-ND-4.0: scale them, but do not change their colors, aspect ratio or anything else.
Link the badge to <https://slint.dev>.

The demo uses the Inter typeface by The Inter Project Authors, under the SIL Open Font License 1.1 (\`Inter-OFL.txt\`).
`,
);

// demo.json.
const sizes = files(join(out, "pkg"))
  .sort()
  .map((file) => {
    const body = readFileSync(file);
    return {
      path: relative(out, file),
      bytes: body.length,
      gzip: gzipSync(body, { level: 9 }).length,
      brotli: brotliCompressSync(body, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length,
      sha256: createHash("sha256").update(body).digest("hex"),
    };
  });
const scenes = JSON.parse(readFileSync(join(DEMO, "scenes.json"), "utf8")).scenes.map(({ id, title }) => ({ id, title }));
const demo = {
  name: "Traybay web demo",
  version: traybayVersion(),
  commit: process.env.GITHUB_SHA ?? null,
  slint,
  entry: "pkg/traybay_web_demo.js",
  canvas: { id: "canvas", width: 380, maxHeight: 400 },
  exports: ["default (init)", "set_scene", "reset", "set_look"],
  scenes,
  looks: ["system", "light", "dark", "contrast"],
  data: ["ready", "failed", "scene", "view", "look", "tip"],
  events: ["traybay-demo-ready", "traybay-demo-error"],
  poster: { light: "poster-light.png", dark: "poster-dark.png" },
  notices: ["notices/SLINT.md", "notices/Inter-OFL.txt", "notices/MadeWithSlint-logo-light.svg", "notices/MadeWithSlint-logo-dark.svg"],
  files: sizes,
};
writeFileSync(join(out, "demo.json"), `${JSON.stringify(demo, null, 2)}\n`);
for (const f of sizes) console.log(`${f.path}: ${f.bytes} bytes, ${f.gzip} gzip, ${f.brotli} brotli`);
console.log(`demo.json: Traybay ${demo.version}, Slint ${slint}, ${scenes.length} scenes`);
