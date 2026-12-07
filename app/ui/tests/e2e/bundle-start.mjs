// A built and installed N8 Tray bundle (macOS .app from the dmg, Linux AppImage
// or deb) starts in a home of its own with the fake app, hosts it, and exits
// when asked.
//
//   node tests/e2e/bundle-start.mjs --exe <installed executable> --fake <n8tray-fake-module>
//
// The window itself is not opened (WKWebView has no WebDriver, and the Linux
// window is covered by webdriver.mjs): the check is that the installed binary
// starts, hosts the app and ends cleanly. Linux runs it under xvfb-run, with
// APPIMAGE_EXTRACT_AND_RUN=1 for an AppImage (runners have no FUSE).
import { spawn } from "node:child_process";
import { logTails, makeHome, fakeIsHosted, parseOptions, sleep, status, until } from "./fake-home.mjs";

const opts = parseOptions();
if (!opts.exe || !opts.fake) {
  console.error("usage: bundle-start.mjs --exe <executable> --fake <fake module>");
  process.exit(2);
}
const home = await makeHome(opts.fake);
const env = { ...process.env, TRAYBAY_HOME: home };
let failed = false;

const t0 = Date.now();
const child = spawn(opts.exe, [], { env, stdio: ["ignore", "inherit", "inherit"] });
let exited = null;
child.on("exit", (code, signal) => (exited = { code, signal }));

try {
  await until("the host's status file", () => (exited ? Promise.reject(new Error(`exited early: ${JSON.stringify(exited)}`)) : status(home)?.version), 60000);
  console.log(`ok - ${opts.exe} started, N8 Tray ${status(home).version} (${Date.now() - t0} ms after launch)`);
  await until("the fake app to run under N8 Tray", () => fakeIsHosted(home), 60000);
  console.log("ok - the fake app is hosted");

  // `--exit` is handed to the running copy by the single-instance plugin.
  const tExit = Date.now();
  spawn(opts.exe, ["--exit"], { env, stdio: "ignore" });
  await until("N8 Tray to exit", () => exited, 60000);
  console.log(`ok - N8 Tray exited on --exit after ${Date.now() - tExit} ms (${JSON.stringify(exited)})`);
} catch (e) {
  failed = true;
  console.log(`not ok - ${e.message}`);
  console.log(logTails(home));
} finally {
  if (!exited) child.kill("SIGKILL");
  await sleep(500);
}
process.exit(failed ? 1 : 0);
