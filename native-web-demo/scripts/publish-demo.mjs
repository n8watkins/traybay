// Publishes a packed web demo (package-demo.mjs) to the R2 bucket every
// desktop app's demo goes to (D62):
//
//   node scripts/publish-demo.mjs --app traybay --version 0.1.0 \
//     --dir <pack folder> --bucket n8builds-demos [--dry-run]
//
//   <app>/<version>/<pack files>   immutable: a version is never overwritten
//   <app>/latest.json              { version, path, demo }, uploaded last
//
// The script is app-agnostic on purpose: another app's release job copies it
// and the workflow job and changes only --app. --dry-run prints each key,
// content type and cache header and calls nothing. A real run needs wrangler
// on the PATH (or WRANGLER_BIN) and CLOUDFLARE_API_TOKEN and
// CLOUDFLARE_ACCOUNT_ID in the environment.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

export const IMMUTABLE = "public, max-age=31536000, immutable";
export const LATEST_CACHE = "public, max-age=300";

const TYPES = {
  ".wasm": "application/wasm",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".json": "application/json",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".txt": "text/plain",
  ".md": "text/markdown",
};

export function contentType(file) {
  const dot = file.lastIndexOf(".");
  const type = dot < 0 ? undefined : TYPES[file.slice(dot).toLowerCase()];
  if (!type) throw new Error(`no content type for ${file}: add its extension to TYPES`);
  return type;
}

function walk(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)],
  );
}

/**
 * The uploads, in the order they run: every versioned file (demo.json
 * last among them, as the marker that the version is complete), then
 * latest.json. `latest` is the file latest.json is read from.
 */
export function plan({ app, version, dir, latest }) {
  if (!/^[a-z][a-z0-9-]*$/.test(app)) throw new Error(`bad app name: ${app}`);
  if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) throw new Error(`bad version: ${version}`);
  const rel = walk(dir).map((f) => relative(dir, f).split(sep).join("/")).sort();
  if (!rel.includes("demo.json")) throw new Error(`no demo.json in ${dir}`);
  const ordered = [...rel.filter((f) => f !== "demo.json"), "demo.json"];
  const uploads = ordered.map((f) => ({
    key: `${app}/${version}/${f}`,
    file: join(dir, ...f.split("/")),
    type: contentType(f),
    cache: IMMUTABLE,
  }));
  uploads.push({ key: `${app}/latest.json`, file: latest, type: "application/json", cache: LATEST_CACHE });
  return uploads;
}

/** The body of latest.json. */
export function latestBody({ app, version, demo }) {
  return `${JSON.stringify({ version, path: `${app}/${version}/`, demo }, null, 2)}\n`;
}

function parse(argv) {
  const o = { dryRun: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--dry-run") o.dryRun = true;
    else if (["--app", "--version", "--dir", "--bucket"].includes(a)) o[a.slice(2)] = argv[++i];
    else throw new Error(`unknown argument: ${a}`);
  }
  for (const k of ["app", "version", "dir", "bucket"]) if (!o[k]) throw new Error(`missing --${k}`);
  o.version = o.version.replace(/^v/, "");
  return o;
}

function main() {
  const o = parse(process.argv.slice(2));
  const demo = JSON.parse(readFileSync(join(o.dir, "demo.json"), "utf8"));
  // A tag that does not match the version the pack was built from is a
  // mistake, not something to publish under the wrong number.
  if (demo.version !== o.version) {
    throw new Error(`demo.json says version ${demo.version}, but the tag says ${o.version}`);
  }
  const latest = join(mkdtempSync(join(tmpdir(), "publish-demo-")), "latest.json");
  writeFileSync(latest, latestBody({ app: o.app, version: o.version, demo }));
  const uploads = plan({ app: o.app, version: o.version, dir: o.dir, latest });

  if (o.dryRun) {
    console.log(`dry run: ${uploads.length} uploads to ${o.bucket}`);
    for (const u of uploads) console.log(`${u.key}\t${u.type}\t${u.cache}`);
    return;
  }

  const wrangler = process.env.WRANGLER_BIN ?? "wrangler";
  const marker = `${o.app}/${o.version}/demo.json`;
  // Versions are immutable: stop when the marker is there. Anything but a
  // clear "no such object" also stops, so an auth or network error never
  // reads as "free".
  let exists = true;
  try {
    execFileSync(wrangler, ["r2", "object", "get", `${o.bucket}/${marker}`, "--remote", "--pipe"], {
      stdio: ["ignore", "ignore", "pipe"],
    });
  } catch (e) {
    const err = `${e.stderr ?? ""}${e.stdout ?? ""}`;
    if (/does not exist|NoSuchKey|not found|10007/i.test(err)) exists = false;
    else throw new Error(`could not check ${marker}:\n${err}`);
  }
  if (exists) throw new Error(`${marker} already exists: versions are immutable, bump the version`);

  for (const u of uploads) {
    console.log(`put ${u.key} (${u.type})`);
    execFileSync(
      wrangler,
      ["r2", "object", "put", `${o.bucket}/${u.key}`, "--remote", "--file", u.file,
        "--content-type", u.type, "--cache-control", u.cache],
      { stdio: "inherit" },
    );
  }
  console.log(`published ${o.app} ${o.version}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
