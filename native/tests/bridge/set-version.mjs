#!/usr/bin/env node
// Sets the root workspace's version ([workspace.package] in Cargo.toml), so
// a CI build carries the version the bridge test needs (the crates read it,
// and so do the Tauri app and the native shell). Runners only: it rewrites a
// tracked file in place.
//
//   node native/tests/bridge/set-version.mjs 0.7.0
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const version = process.argv[2] ?? "";
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error(`set-version: "${version}" is not a version like 1.2.3`);
  process.exit(1);
}
const file = join(dirname(fileURLToPath(import.meta.url)), "../../../Cargo.toml");
const text = readFileSync(file, "utf8");
const section = text.match(/^\[workspace\.package\]\r?\n(?:(?!\[).*\r?\n)*?version = "(\d+\.\d+\.\d+)"/m);
if (!section) {
  console.error("set-version: no version in [workspace.package] of Cargo.toml");
  process.exit(1);
}
const updated = text.replace(section[0], section[0].replace(`version = "${section[1]}"`, `version = "${version}"`));
writeFileSync(file, updated);
console.log(`Cargo.toml: ${section[1]} -> ${version}`);
