// Tests for verify-updater-signature.mjs, against signatures the Tauri CLI
// writes. They need the root's dependencies (`npm ci`, which installs the
// Tauri CLI the release workflows sign with) and are skipped without them.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./verify-updater-signature.mjs", import.meta.url));
const tauri = fileURLToPath(new URL("../node_modules/@tauri-apps/cli/tauri.js", import.meta.url));
// Locally the tests are skipped without the CLI; in CI (CI=true) they run and
// fail, so a missing CLI can never make them pass by not running.
const skip = existsSync(tauri) || process.env.CI ? false : "the root's dependencies are not installed";
const dir = mkdtempSync(join(tmpdir(), "verify-sig-"));
const tauriRun = (...a) => spawnSync(process.execPath, [tauri, ...a], { encoding: "utf8" });

function keypair(name) {
  assert.ok(existsSync(tauri), "the Tauri CLI is missing: run `npm ci`");
  const key = join(dir, `${name}.key`);
  const made = tauriRun("signer", "generate", "--ci", "-w", key);
  assert.equal(made.status, 0, made.stderr);
  return { key, pub: `${key}.pub` };
}

test("the app's key file is the key the app builds in, and a minisign key", () => {
  const file = readFileSync(fileURLToPath(new URL("../native/updater-key.pub", import.meta.url)), "utf8");
  const update = readFileSync(fileURLToPath(new URL("../native/src/update.rs", import.meta.url)), "utf8");
  const built = update.match(/^pub const TRAYBAY_KEY: &str = "([^"]+)";$/m);
  assert.ok(built, "native/src/update.rs has no TRAYBAY_KEY");
  assert.equal(file, `${built[1]}\n`, "native/updater-key.pub must be TRAYBAY_KEY, byte for byte, and one line break");
  assert.match(Buffer.from(file, "base64").toString("utf8"), /^untrusted comment: minisign public key: 9502A66874EE16A3\n/);
});

const setup = join(dir, "setup.exe");
writeFileSync(setup, "pretend installer bytes");
const verify = (pub, version, file = setup, sig = `${setup}.sig`) =>
  spawnSync(process.execPath, [script, "--file", file, "--sig", sig, "--pubkey", pub, "--version", version], { encoding: "utf8" });

test("a signature with the version verifies; the wrong version, file or key does not", { skip }, () => {
  const mine = keypair("mine");
  const other = keypair("other");
  const signed = tauriRun("signer", "sign", "-f", mine.key, "-p", "", "--app-version", "0.7.0-rc.1", setup);
  assert.equal(signed.status, 0, signed.stderr);

  const good = verify(mine.pub, "0.7.0-rc.1");
  assert.equal(good.status, 0, good.stderr);
  assert.equal(verify(mine.pub, "v0.7.0-rc.1").status, 0);

  const wrongVersion = verify(mine.pub, "0.7.0-rc.2");
  assert.equal(wrongVersion.status, 1);
  assert.match(wrongVersion.stderr, /does not name version 0.7.0-rc.2/);
  assert.equal(verify(mine.pub, "0.7.0").status, 1, "a prefix of the version is not the version");

  const tampered = join(dir, "tampered.exe");
  writeFileSync(tampered, "other bytes");
  const bad = verify(mine.pub, "0.7.0-rc.1", tampered, `${setup}.sig`);
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /does not match/);

  const wrongKey = verify(other.pub, "0.7.0-rc.1");
  assert.equal(wrongKey.status, 1);
  assert.match(wrongKey.stderr, /another key/);
});

test("a signature without a version is refused", { skip }, () => {
  const mine = keypair("unversioned");
  const file = join(dir, "plain.exe");
  writeFileSync(file, "x");
  assert.equal(tauriRun("signer", "sign", "-f", mine.key, "-p", "", file).status, 0);
  const r = verify(mine.pub, "0.7.0-rc.1", file, `${file}.sig`);
  assert.equal(r.status, 1);
  assert.match(r.stderr, /does not name version/);
});

test("a flag whose value is another flag is refused", () => {
  const r = spawnSync(process.execPath, [script, "--file", "--sig", "x"], { encoding: "utf8" });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /--file needs a value/);
});
