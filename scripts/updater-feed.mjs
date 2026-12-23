#!/usr/bin/env node
// Writes the update feed in the old 0.6.x app's format (latest.json): the version,
// its notes and, per platform, the download URL and the minisign signature
// the build wrote next to the installer (.sig).
//
//   node scripts/updater-feed.mjs --version 0.2.0 --out latest.json \
//     --platform windows-x86_64 --url https://.../N8.Tray_0.2.0_x64-setup.exe \
//     --sig "target/release/bundle/nsis/Traybay_0.2.0_x64-setup.exe.sig" \
//     [--notes-file notes.md] [--allow-http] [--feed-name beta.json]
//
// --feed-name changes what --out means: --out is then the folder the feed
// goes into and --feed-name its file name (beta.json,
// traybay-beta-windows.json), so a channel's feed is named in one place. The
// name must be a plain *.json file name, never a path.
//
// --platform, --url and --sig repeat together, once per platform. Plain HTTP
// URLs are refused unless --allow-http (the end-to-end test serves the
// update from this computer). No dependencies.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
// A flag's value is never another flag: `--out --feed-name` is a mistake, not a
// folder called "--feed-name".
const valueOf = (name, at) => {
  const value = args[at + 1];
  if (value === undefined || value.startsWith("--")) fail(`--${name} needs a value`);
  return value;
};
const one = (name) => {
  const at = args.indexOf(`--${name}`);
  return at === -1 ? undefined : valueOf(name, at);
};
const all = (name) => args.flatMap((a, i) => (a === `--${name}` ? [valueOf(name, i)] : []));
const fail = (message) => {
  console.error(`updater-feed: ${message}`);
  process.exit(1);
};

const version = (one("version") ?? "").replace(/^v/, "");
if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z.-]+)?$/.test(version)) fail(`"${version}" is not a version like 1.2.3`);
let out = one("out") ?? fail("--out is required");
if (args.includes("--feed-name")) {
  const feedName = one("feed-name") ?? "";
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*\.json$/.test(feedName) || feedName.includes("..")) {
    fail(`"${feedName}" is not a plain feed file name like beta.json`);
  }
  mkdirSync(out, { recursive: true });
  out = join(out, feedName);
}
const platforms = all("platform");
const urls = all("url");
const sigs = all("sig");
if (!platforms.length || platforms.length !== urls.length || urls.length !== sigs.length) {
  fail("give --platform, --url and --sig once each per platform");
}
const allowHttp = args.includes("--allow-http");

const feed = {
  version,
  notes: one("notes-file") ? readFileSync(one("notes-file"), "utf8").trim() : "",
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  platforms: {},
};
platforms.forEach((platform, i) => {
  if (!/^(windows|darwin|linux)-(x86_64|aarch64|i686|armv7)(-[a-z]+)?$/.test(platform)) fail(`"${platform}" is not an updater platform like windows-x86_64`);
  let url;
  try {
    url = new URL(urls[i]);
  } catch {
    fail(`"${urls[i]}" is not a URL`);
  }
  if (url.protocol !== "https:" && !(allowHttp && url.protocol === "http:")) fail(`${url} must be HTTPS`);
  const signature = readFileSync(sigs[i], "utf8").trim();
  // A signature is the base64 of a minisign signature file.
  const decoded = Buffer.from(signature, "base64").toString("utf8");
  if (!decoded.startsWith("untrusted comment:")) fail(`${sigs[i]} is not a Tauri updater signature`);
  feed.platforms[platform] = { signature, url: url.href };
});

writeFileSync(out, `${JSON.stringify(feed, null, 2)}\n`);
console.log(`updater-feed: ${out}: ${version} for ${platforms.join(", ")}`);
