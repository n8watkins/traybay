#!/usr/bin/env node
// Sets one value in a JSON file and keeps everything else as it is, the way
// a user's change in the window would (the bridge test turns update checks
// off and on in the test home's settings.json between its steps).
//
//   node native/tests/bridge/set-json.mjs <file> updates.check false
import { readFileSync, writeFileSync } from "node:fs";

const [file, path, raw] = process.argv.slice(2);
if (!file || !path || raw === undefined) {
  console.error("usage: set-json.mjs <file> <dotted.path> <JSON value>");
  process.exit(1);
}
const raw0 = readFileSync(file, "utf8");
const text = raw0.charCodeAt(0) === 0xfeff ? raw0.slice(1) : raw0;
const doc = JSON.parse(text);
const keys = path.split(".");
let node = doc;
for (const key of keys.slice(0, -1)) {
  if (typeof node[key] !== "object" || node[key] === null) node[key] = {};
  node = node[key];
}
node[keys.at(-1)] = JSON.parse(raw);
writeFileSync(file, `${JSON.stringify(doc, null, 2)}\n`);
console.log(`${file}: ${path} = ${raw}`);
