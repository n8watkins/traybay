// An update end to end on macOS and Linux, as a user gets one but without the
// window: the older N8 Tray is started from where it was installed (a Linux
// AppImage, or the .app unpacked from its .tar.gz), reads a feed served from
// this computer, and the test build's `--install-update` (cargo feature e2e)
// does what a click on Install does: download, verify the signature, replace
// itself in place, restart. The check is that the restarted copy is the new
// version and that what is installed is the new one: on macOS the .app's own
// CFBundleShortVersionString, on Linux the AppImage byte for byte.
//
//   node tests/e2e/update-unix.mjs --exe <installed older executable> --installed <AppImage or .app>
//        --payload <new .AppImage or .app.tar.gz> --sig <its .sig> --platform linux-x86_64
//        --new-version 0.1.1 --fake <n8tray-fake-module>
//
// Both builds are signed with one throwaway key whose public half both carry,
// and built with dangerousInsecureTransportProtocol (the feed is plain HTTP).
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { fakeIsHosted, logTails, makeHome, parseOptions, status, stopHost, until } from "./fake-home.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "../../../..");
const opts = parseOptions();
for (const need of ["exe", "installed", "payload", "sig", "platform", "new-version", "fake"]) {
  if (!opts[need]) {
    console.error(`update-unix: --${need} is required`);
    process.exit(2);
  }
}
const newVersion = opts["new-version"];

const served = mkdtempSync(join(tmpdir(), "n8tray-update-feed-"));
const payloadName = basename(opts.payload).replace(/\s+/g, "_");
copyFileSync(opts.payload, join(served, payloadName));
const server = createServer((req, res) => {
  const file = join(served, basename(new URL(req.url, "http://x").pathname));
  if (!existsSync(file)) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "content-type": file.endsWith(".json") ? "application/json" : "application/octet-stream" });
  res.end(readFileSync(file));
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = `http://127.0.0.1:${server.address().port}`;
execFileSync(
  process.execPath,
  [join(repo, "scripts/updater-feed.mjs"), "--version", newVersion, "--out", join(served, "latest.json"), "--platform", opts.platform, "--url", `${base}/${payloadName}`, "--sig", opts.sig, "--allow-http"],
  { stdio: "inherit" },
);

const home = await makeHome(opts.fake);
const env = { ...process.env, TRAYBAY_HOME: home, TRAYBAY_UPDATE_FEED: `${base}/latest.json` };
let failed = false;

const child = spawn(opts.exe, ["--install-update"], { env, stdio: ["ignore", "inherit", "inherit"] });
child.on("exit", (code, signal) => console.log(`the older N8 Tray's process ended (${JSON.stringify({ code, signal })})`));

try {
  const oldVersion = await until("the older N8 Tray's status file", () => status(home)?.version, 60000);
  if (oldVersion === newVersion) throw new Error(`the installed N8 Tray is already ${newVersion}`);
  console.log(`ok - the older N8 Tray ${oldVersion} started`);

  await until(`a status file for ${newVersion} (the restarted copy)`, () => status(home)?.version === newVersion, 180000);
  console.log(`ok - N8 Tray restarted by itself on ${newVersion}`);
  await until("the fake app to run under the new N8 Tray", () => fakeIsHosted(home), 60000);
  console.log("ok - the new copy hosts the fake app");
  if (statSync(opts.installed).isDirectory()) {
    // macOS: the .app's own Info.plist names its version.
    const plist = join(opts.installed, "Contents", "Info.plist");
    const version = execFileSync("/usr/libexec/PlistBuddy", ["-c", "Print :CFBundleShortVersionString", plist], { encoding: "utf8" }).trim();
    if (version !== newVersion) throw new Error(`the installed .app's CFBundleShortVersionString is ${version}, not ${newVersion}`);
    console.log(`ok - the installed .app's CFBundleShortVersionString is ${version}`);
  } else {
    // Linux: the AppImage on disk is now byte for byte the one the feed served.
    const sha = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");
    if (sha(opts.installed) !== sha(opts.payload)) throw new Error("the installed AppImage is not byte for byte the AppImage the feed served");
    console.log("ok - the installed AppImage is byte for byte the one the feed served");
  }
} catch (e) {
  failed = true;
  console.log(`not ok - ${e.message}`);
  console.log(logTails(home, 100));
} finally {
  // End whichever copy runs now (the restarted one is not our child): ask it
  // to exit and wait for its process (the pid in its lease) to be gone.
  await stopHost(opts.exe, env, home);
  child.kill("SIGKILL");
  server.close();
}
process.exit(failed ? 1 : 0);
