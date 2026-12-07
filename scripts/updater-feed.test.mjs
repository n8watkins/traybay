// Tests for updater-feed.mjs: `node --test scripts/`.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./updater-feed.mjs", import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "updater-feed-"));
const sigText = "untrusted comment: signature from tauri secret key\nAAAA\ntrusted comment: timestamp:1\tfile:x.exe\tversion:0.7.0-rc.1\nBBBB\n";
const sig = join(dir, "setup.sig");
writeFileSync(sig, Buffer.from(sigText).toString("base64"));
const url = "https://github.com/n8watkins/traybay/releases/download/beta/Traybay_0.7.0-rc.1_x64-setup.exe";

const run = (...extra) => spawnSync(process.execPath, [script, "--version", "0.7.0-rc.1", "--platform", "windows-x86_64", "--url", url, "--sig", sig, ...extra], { encoding: "utf8" });

test("--out alone is the feed file, as before", () => {
  const out = join(dir, "latest.json");
  const r = run("--out", out);
  assert.equal(r.status, 0, r.stderr);
  const feed = JSON.parse(readFileSync(out, "utf8"));
  assert.equal(feed.version, "0.7.0-rc.1");
  assert.equal(feed.platforms["windows-x86_64"].url, url);
  assert.equal(feed.platforms["windows-x86_64"].signature, Buffer.from(sigText).toString("base64"));
});

test("--feed-name makes --out a folder and names the feed in it", () => {
  const out = join(dir, "beta-folder", "nested");
  const r = run("--out", out, "--feed-name", "beta.json");
  assert.equal(r.status, 0, r.stderr);
  const feed = JSON.parse(readFileSync(join(out, "beta.json"), "utf8"));
  assert.equal(feed.version, "0.7.0-rc.1");
  assert.equal(existsSync(join(out, "latest.json")), false);
});

test("--feed-name takes a per-system name", () => {
  const out = join(dir, "per-system");
  assert.equal(run("--out", out, "--feed-name", "traybay-beta-windows.json").status, 0);
  assert.equal(existsSync(join(out, "traybay-beta-windows.json")), true);
});

for (const bad of ["", "beta", "beta.txt", "../beta.json", "a/beta.json", "a\\beta.json", ".json", "..json", "be ta.json"]) {
  test(`--feed-name ${JSON.stringify(bad)} is refused and writes nothing`, () => {
    const out = join(dir, `refused-${Buffer.from(bad).toString("hex")}`);
    const r = run("--out", out, "--feed-name", bad);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /not a plain feed file name/);
    assert.equal(existsSync(out), false);
  });
}

test("a flag without a value, or whose value is another flag, is refused", () => {
  const none = run("--out", join(dir, "novalue"), "--feed-name");
  assert.equal(none.status, 1);
  assert.match(none.stderr, /--feed-name needs a value/);
  const flag = run("--out", "--feed-name", "beta.json");
  assert.equal(flag.status, 1);
  assert.match(flag.stderr, /--out needs a value/);
  assert.equal(existsSync("--feed-name"), false);
  const repeated = spawnSync(process.execPath, [script, "--version", "0.7.0", "--out", dir, "--platform", "windows-x86_64", "--url", "--sig", "--sig", sig], { encoding: "utf8" });
  assert.equal(repeated.status, 1);
  assert.match(repeated.stderr, /--url needs a value/);
});

test("the other checks still hold with --feed-name", () => {
  const http = spawnSync(process.execPath, [script, "--version", "0.7.0-rc.1", "--platform", "windows-x86_64", "--url", "http://example.com/a.exe", "--sig", sig, "--out", dir, "--feed-name", "x.json"], { encoding: "utf8" });
  assert.equal(http.status, 1);
  assert.match(http.stderr, /must be HTTPS/);
  const version = spawnSync(process.execPath, [script, "--version", "nope", "--out", dir, "--feed-name", "x.json"], { encoding: "utf8" });
  assert.equal(version.status, 1);
});
