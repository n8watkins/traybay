#!/usr/bin/env node
// App release's last step on the GitHub Release (app-release.yml, job
// publish): uploads the installer, its signature, the checksums and the feeds,
// and only then makes the release public, as the latest (D76). The Release
// workflow left it as a draft with its notes, so nobody ever meets a release
// without an installer.
//
//   node scripts/publish-release.mjs --tag vX.Y.Z --dir app-release
//
// Safe to run again:
//   - still a draft: every file is uploaded again, replacing what a run that
//     stopped left there; nobody could have downloaded it;
//   - public with these very files (by SHA-256): nothing is uploaded, only the
//     public addresses are checked again;
//   - public with other files of the same names: refused. People may already
//     have downloaded them;
//   - public without them (a release from before D76): they are added.
// A draft older than the latest release is refused: publishing it as the
// latest would point every installed copy's feed at an old version.
//
// Needs the gh CLI with GH_TOKEN (contents: write; only then does GitHub show
// drafts) and GITHUB_REPOSITORY. PUBLIC_WAIT (seconds between tries at the
// public addresses) and PUBLIC_BASE are for the tests.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { compare } from "./semver-compare.mjs";

const FEEDS = ["traybay-windows.json", "latest.json"];
const TRIES = 10;

/**
 * What to do with the release.
 *   release  { isDraft, assets: [{ name, digest }] } as `gh release view` gives it
 *   files    Map(name -> "sha256:...") of what this run built
 *   latest   the latest public release's tag, or null when there is none
 * Returns { upload: [names], clobber, publish } or { error }.
 */
export function plan(tag, release, files, latest) {
  const names = [...files.keys()];
  if (release.isDraft) {
    if (latest !== null && compare(tag.slice(1), latest.slice(1)) <= 0) {
      return { error: `${tag} is not newer than the latest release ${latest}, so it is not published over it` };
    }
    return { upload: names, clobber: true, publish: true };
  }
  const there = release.assets.filter((asset) => files.has(asset.name));
  const other = there.filter((asset) => asset.digest !== files.get(asset.name)).map((asset) => asset.name);
  if (other.length) {
    return { error: `${tag} is public and already has another ${other.join(", ")}; people may have downloaded it, so it is not replaced` };
  }
  const have = new Set(there.map((asset) => asset.name));
  return { upload: names.filter((name) => !have.has(name)), clobber: false, publish: false };
}

const fail = (message) => {
  console.error(`::error::${message}`);
  process.exit(1);
};

async function served(url, method) {
  try {
    const response = await fetch(url, { method });
    if (!response.ok) return null;
    return method === "HEAD" ? true : await response.json();
  } catch {
    return null;
  }
}

async function main() {
  const { values } = parseArgs({ options: { tag: { type: "string" }, dir: { type: "string" } } });
  const { tag, dir } = values;
  const repo = process.env.GITHUB_REPOSITORY;
  if (!repo) fail("GITHUB_REPOSITORY is not set.");
  if (!dir || !/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag ?? "")) fail("Usage: publish-release.mjs --tag vX.Y.Z --dir <folder>");

  const gh = (...args) => spawnSync("gh", [...args, "--repo", repo], { encoding: "utf8" });
  const must = (...args) => {
    const result = gh(...args);
    if (result.status !== 0) fail(`gh ${args.slice(0, 2).join(" ")} failed: ${result.stderr.trim()}`);
    return result.stdout;
  };

  const files = new Map(
    readdirSync(dir)
      .sort()
      .map((name) => [name, `sha256:${createHash("sha256").update(readFileSync(join(dir, name))).digest("hex")}`]),
  );
  const setup = `Traybay_${tag.slice(1)}_x64-setup.exe`;
  for (const name of [setup, `${setup}.sig`, ...FEEDS]) if (!files.has(name)) fail(`${dir} has no ${name}.`);

  const view = () => JSON.parse(must("release", "view", tag, "--json", "isDraft,assets"));
  // Without a tag, `gh release view` is the latest public release.
  const newest = gh("release", "view", "--json", "tagName");
  if (newest.status !== 0 && !/release not found/i.test(newest.stderr)) fail(`Could not read the latest release: ${newest.stderr.trim()}`);
  const latest = newest.status === 0 ? JSON.parse(newest.stdout).tagName : null;

  const todo = plan(tag, view(), files, latest);
  if (todo.error) fail(`${todo.error}.`);
  if (todo.upload.length) must("release", "upload", tag, ...todo.upload.map((name) => join(dir, name)), ...(todo.clobber ? ["--clobber"] : []));
  const uploaded = new Map(view().assets.map((asset) => [asset.name, asset.digest]));
  const wrong = [...files].filter(([name, digest]) => uploaded.get(name) !== digest).map(([name]) => name);
  if (wrong.length) fail(`${tag} does not hold what this run built (${wrong.join(", ")})${todo.publish ? "; it stays a draft" : ""}.`);
  if (todo.publish) must("release", "edit", tag, "--draft=false", "--latest");
  console.log(`${tag}: ${todo.upload.length} file(s) uploaded${todo.publish ? ", and the release is public" : ""}.`);

  // Each feed must name a file people can really download. GitHub can take a
  // moment to serve a release it just made public.
  const base = process.env.PUBLIC_BASE ?? "https://github.com";
  const wait = Number(process.env.PUBLIC_WAIT ?? 6) * 1000;
  for (const feed of FEEDS) {
    let url;
    for (let attempt = 1; attempt <= TRIES; attempt++) {
      const json = await served(`${base}/${repo}/releases/download/${tag}/${feed}`, "GET");
      url = json?.platforms?.["windows-x86_64"]?.url;
      if (url && (await served(url, "HEAD"))) break;
      url = undefined;
      if (attempt < TRIES) await new Promise((done) => setTimeout(done, wait));
    }
    if (!url) fail(`${tag} is public, but ${feed} or the installer it names is not served: check the release now.`);
    console.log(`Published ${feed}: ${url}`);
  }
}

if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) await main();
