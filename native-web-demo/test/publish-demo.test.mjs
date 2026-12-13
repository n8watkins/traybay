// The key list, content types and cache headers of publish-demo.mjs, on a
// fake pack. No browser and no network.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { IMMUTABLE, LATEST_CACHE, contentType, latestBody, plan } from "../scripts/publish-demo.mjs";

function fakePack() {
  const dir = mkdtempSync(join(tmpdir(), "pack-"));
  for (const d of ["pkg/snippets/x", "notices"]) mkdirSync(join(dir, d), { recursive: true });
  for (const f of [
    "pkg/traybay_web_demo_bg.wasm",
    "pkg/traybay_web_demo.js",
    "pkg/snippets/x/inline0.js",
    "poster-light.png",
    "poster-dark.png",
    "demo.json",
    "notices/SLINT.md",
    "notices/Inter-OFL.txt",
    "notices/MadeWithSlint-logo-light.svg",
  ]) writeFileSync(join(dir, f), "x");
  return dir;
}

test("every versioned file, demo.json last of them, then latest.json", () => {
  const u = plan({ app: "traybay", version: "1.2.3", dir: fakePack(), latest: "/tmp/latest.json" });
  const keys = u.map((x) => x.key);
  assert.deepEqual(keys, [
    "traybay/1.2.3/notices/Inter-OFL.txt",
    "traybay/1.2.3/notices/MadeWithSlint-logo-light.svg",
    "traybay/1.2.3/notices/SLINT.md",
    "traybay/1.2.3/pkg/snippets/x/inline0.js",
    "traybay/1.2.3/pkg/traybay_web_demo.js",
    "traybay/1.2.3/pkg/traybay_web_demo_bg.wasm",
    "traybay/1.2.3/poster-dark.png",
    "traybay/1.2.3/poster-light.png",
    "traybay/1.2.3/demo.json",
    "traybay/latest.json",
  ]);
  for (const x of u.slice(0, -1)) assert.equal(x.cache, IMMUTABLE);
  assert.equal(u.at(-1).cache, LATEST_CACHE);
});

test("content types", () => {
  assert.equal(contentType("a.wasm"), "application/wasm");
  assert.equal(contentType("a.js"), "text/javascript");
  assert.equal(contentType("a.json"), "application/json");
  assert.equal(contentType("a.png"), "image/png");
  assert.equal(contentType("a.svg"), "image/svg+xml");
  assert.equal(contentType("a.txt"), "text/plain");
  assert.equal(contentType("a.md"), "text/markdown");
  assert.throws(() => contentType("a.bin"));
});

test("bad input is refused", () => {
  const dir = fakePack();
  assert.throws(() => plan({ app: "Bad App", version: "1.2.3", dir, latest: "l" }));
  assert.throws(() => plan({ app: "traybay", version: "v1.2.3", dir, latest: "l" }));
  assert.throws(() => plan({ app: "traybay", version: "1.2", dir, latest: "l" }));
});

test("latest.json points at the version folder", () => {
  const body = JSON.parse(latestBody({ app: "traybay", version: "1.2.3", demo: { name: "d" } }));
  assert.deepEqual(body, { version: "1.2.3", path: "traybay/1.2.3/", demo: { name: "d" } });
});
