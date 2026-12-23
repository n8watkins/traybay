// Tests for publish-release.mjs: `node --test scripts/`. A fake `gh` on PATH
// and a local server stand in for GitHub; nothing here reaches it.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./publish-release.mjs", import.meta.url));
const REPO = "n8watkins/traybay";
const SETUP = "Traybay_1.2.3_x64-setup.exe";

// Keeps the release in state.json as GitHub would, and logs each call.
const FAKE_GH = `#!/usr/bin/env node
const { appendFileSync, readFileSync, writeFileSync } = require("node:fs");
const { createHash } = require("node:crypto");
const { basename } = require("node:path");
const at = process.env.FAKE_GH + "/state.json";
const state = JSON.parse(readFileSync(at, "utf8"));
const args = process.argv.slice(2);
appendFileSync(process.env.FAKE_GH + "/calls", args.slice(0, 2).join(" ") + "\\n");
const no = (text) => { console.error(text); process.exit(1); };
if (args[1] === "view" && args[2] === "--json") {
  if (!state.latest) no("release not found");
  console.log(JSON.stringify({ tagName: state.latest }));
} else if (args[1] === "view") {
  if (!state.release) no("release not found");
  console.log(JSON.stringify(state.release));
} else if (args[1] === "upload") {
  if (state.uploadFails) no("HTTP 502");
  for (const file of args.slice(3, args.findIndex((a, i) => i > 2 && a.startsWith("--")))) {
    const name = basename(file);
    const old = state.release.assets.findIndex((a) => a.name === name);
    if (old !== -1 && !args.includes("--clobber")) no("asset under the same name already exists: " + name);
    if (old !== -1) state.release.assets.splice(old, 1);
    state.release.assets.push({ name, digest: "sha256:" + createHash("sha256").update(readFileSync(file)).digest("hex") });
  }
} else if (args[1] === "edit") {
  if (!args.includes("--draft=false") || !args.includes("--latest")) no("unexpected edit");
  state.release.isDraft = false;
}
writeFileSync(at, JSON.stringify(state));
`;

let server;
let base;
before(async () => {
  // Serves a release's files only once the fake release is public.
  server = createServer((request, response) => {
    const [, home, rest] = request.url.match(/^\/([^/]+)\/(.*)$/);
    const state = JSON.parse(readFileSync(join(tmpdir(), home, "state.json"), "utf8"));
    const name = rest.split("/").pop();
    if (state.release.isDraft || state.notServed || !state.release.assets.some((a) => a.name === name)) {
      response.writeHead(404).end();
      return;
    }
    const setup = `${base}/${home}/${REPO}/releases/download/v1.2.3/${SETUP}`;
    response.writeHead(200).end(request.method === "HEAD" ? undefined : JSON.stringify({ platforms: { "windows-x86_64": { url: setup } } }));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  base = `http://127.0.0.1:${server.address().port}`;
});
after(() => server.close());

const FILES = { [SETUP]: "setup", [`${SETUP}.sig`]: "sig", "Traybay_1.2.3_SHA256SUMS.txt": "sums", "latest.json": "{}", "traybay-windows.json": "{ }" };
const digest = (text) => `sha256:${createHash("sha256").update(text).digest("hex")}`;
const built = Object.entries(FILES).map(([name, text]) => ({ name, digest: digest(text) }));

async function publish(state, files = FILES) {
  const home = mkdtempSync(join(tmpdir(), "publish-release-"));
  const bin = join(home, "bin");
  const dir = join(home, "app-release");
  mkdirSync(bin);
  mkdirSync(dir);
  writeFileSync(join(bin, "gh"), FAKE_GH);
  chmodSync(join(bin, "gh"), 0o755);
  writeFileSync(join(home, "calls"), "");
  writeFileSync(join(home, "state.json"), JSON.stringify(state));
  for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, name), text);
  const child = spawn(process.execPath, [script, "--tag", "v1.2.3", "--dir", dir], {
    env: { ...process.env, PATH: bin + delimiter + process.env.PATH, FAKE_GH: home, GITHUB_REPOSITORY: REPO, PUBLIC_BASE: `${base}/${home.split("/").pop()}`, PUBLIC_WAIT: "0" },
  });
  let output = "";
  child.stdout.on("data", (text) => (output += text));
  child.stderr.on("data", (text) => (output += text));
  const status = await new Promise((done) => child.on("close", done));
  return {
    status,
    output,
    calls: readFileSync(join(home, "calls"), "utf8").trim().split("\n"),
    release: JSON.parse(readFileSync(join(home, "state.json"), "utf8")).release,
  };
}

const notes = { name: "releases.json", digest: digest("notes") };

test("a draft gets every file, then becomes public", async () => {
  const r = await publish({ latest: "v1.2.2", release: { isDraft: true, assets: [notes] } });
  assert.equal(r.status, 0, r.output);
  assert.equal(r.release.isDraft, false);
  assert.equal(r.release.assets.length, built.length + 1);
  assert.ok(r.calls.indexOf("release upload") < r.calls.indexOf("release edit"), "the files come first");
});

test("a draft with a stopped run's files gets them again", async () => {
  const r = await publish({ latest: "v1.2.2", release: { isDraft: true, assets: [notes, { name: SETUP, digest: digest("half") }] } });
  assert.equal(r.status, 0, r.output);
  assert.equal(r.release.assets.find((a) => a.name === SETUP).digest, digest("setup"));
  assert.equal(r.release.isDraft, false);
});

test("a failed upload leaves the draft a draft", async () => {
  const r = await publish({ latest: "v1.2.2", uploadFails: true, release: { isDraft: true, assets: [] } });
  assert.equal(r.status, 1);
  assert.equal(r.release.isDraft, true);
});

test("a draft older than the latest release is not published", async () => {
  for (const latest of ["v1.2.10", "v1.2.3"]) {
    const r = await publish({ latest, release: { isDraft: true, assets: [] } });
    assert.equal(r.status, 1);
    assert.match(r.output, /not newer than the latest release/);
    assert.equal(r.release.isDraft, true);
    assert.ok(!r.calls.includes("release upload"));
  }
});

test("the first release needs no latest one", async () => {
  const r = await publish({ latest: null, release: { isDraft: true, assets: [] } });
  assert.equal(r.status, 0, r.output);
});

test("a public release with these files is only checked again", async () => {
  const r = await publish({ latest: "v1.2.3", release: { isDraft: false, assets: [notes, ...built] } });
  assert.equal(r.status, 0, r.output);
  assert.ok(!r.calls.includes("release upload") && !r.calls.includes("release edit"), r.calls.join());
});

test("a public release's files are never replaced", async () => {
  const r = await publish({ latest: "v1.2.3", release: { isDraft: false, assets: [{ name: SETUP, digest: digest("other") }] } });
  assert.equal(r.status, 1);
  assert.match(r.output, /already has another Traybay_1\.2\.3_x64-setup\.exe/);
  assert.ok(!r.calls.includes("release upload"));
});

test("a public release without them gets them", async () => {
  const r = await publish({ latest: "v1.2.3", release: { isDraft: false, assets: [notes] } });
  assert.equal(r.status, 0, r.output);
  assert.equal(r.release.assets.length, built.length + 1);
});

test("a release that is not served, or not there, fails", async () => {
  const hidden = await publish({ latest: "v1.2.2", notServed: true, release: { isDraft: true, assets: [] } });
  assert.equal(hidden.status, 1);
  assert.match(hidden.output, /not served/);
  const missing = await publish({ latest: "v1.2.2", release: null });
  assert.equal(missing.status, 1);
  assert.match(missing.output, /release not found/);
});

test("a folder without the installer is refused before GitHub is asked", async () => {
  const { [SETUP]: _, ...rest } = FILES;
  const r = await publish({ latest: "v1.2.2", release: { isDraft: true, assets: [] } }, rest);
  assert.equal(r.status, 1);
  assert.deepEqual(r.calls, [""]);
});
