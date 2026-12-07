// The real window in the real app, through tauri-driver (WebDriver): N8 Tray
// starts in its own folders with two fake apps, opens its window, shows a
// row per app with the app's own icon, starts and stops an app from its row,
// opens a panel and comes back with Escape, pins and unpins an app (the "more"
// line and All apps), switches Compact rows and the window's height, and sets
// an app's memory warning. Windows (msedgedriver) and Linux
// (WebKitWebDriver); tauri-driver has no macOS support.
//
//   node tests/e2e/webdriver.mjs --app <n8tray> --fake <n8tray-fake-module>
//        [--driver tauri-driver] [--native-driver <msedgedriver>] [--out <dir>]
//
// No dependencies: WebDriver is HTTP and JSON.
import { spawn } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const opts = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => (a.startsWith("--") ? [...acc, [a.slice(2), all[i + 1]]] : acc), []),
);
const app = resolve(opts.app);
const fake = resolve(opts.fake);
const out = resolve(opts.out ?? join(here, "../../screens"));
const DRIVER = "http://127.0.0.1:4444";
const ELEMENT = "element-6066-11e4-a52f-4a5d6dc9c3b2";
// W3C drivers key an element by ELEMENT; older ones by "ELEMENT".
const idOf = (e) => {
  const id = e?.[ELEMENT] ?? e?.ELEMENT ?? Object.values(e ?? {})[0];
  if (typeof id !== "string") throw new Error(`no element id in ${JSON.stringify(e)}`);
  return id;
};

function freePort() {
  return new Promise((ok) => {
    const s = createServer().listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => ok(port));
    });
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function until(what, fn, ms = 30000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    await sleep(200);
  }
  throw new Error(`Timed out waiting for ${what}${last ? `: ${last.message}` : ""}`);
}

async function wd(method, path, body) {
  const res = await fetch(`${DRIVER}${path}`, {
    method,
    headers: { "content-type": "application/json" },
    body: body ? JSON.stringify(body) : undefined,
  });
  const json = await res.json();
  if (!res.ok || json.value?.error) throw new Error(`${method} ${path}: ${json.value?.message ?? res.status}`);
  return json.value;
}

// The fake apps live in their own folder with an icon, like installed apps.
const home = mkdtempSync(join(tmpdir(), "n8tray-e2e-"));
const install = join(home, "apps", "fake");
mkdirSync(install, { recursive: true });
mkdirSync(join(home, "modules"), { recursive: true });
const exe = join(install, basename(fake));
copyFileSync(fake, exe);
copyFileSync(join(here, "../../../../spec/examples/icons/voicedock.svg"), join(install, "one.svg"));
const port = await freePort();
const manifest = (id, name, status, args, extra = {}) => ({
  contract: 3,
  id,
  name,
  version: "1.0.0",
  group: "Test",
  installDir: install,
  status,
  run: { program: basename(fake), args: [...args, "--id", id, "--exit-after-seconds", "240"], stop: { type: status.type === "http" ? "http" : "terminate", graceSeconds: 5 } },
  ...extra,
});
writeFileSync(
  join(home, "modules", "fakeone.json"),
  JSON.stringify(
    manifest("fakeone", "Fake one", { type: "http", url: `http://127.0.0.1:${port}/traybay/v3/status`, intervalSeconds: 1, timeoutMs: 1000 }, ["--status", "http", "--port", String(port), "--interval-seconds", "1"], {
      icon: "one.svg",
      autoStartDefault: true,
    }),
  ),
);
writeFileSync(
  join(home, "modules", "faketwo.json"),
  JSON.stringify(manifest("faketwo", "Fake two", { type: "file", intervalSeconds: 1 }, ["--status", "file", "--interval-seconds", "1"])),
);

const driverArgs = opts["native-driver"] ? ["--native-driver", opts["native-driver"]] : [];
const driver = spawn(opts.driver ?? "tauri-driver", driverArgs, {
  env: { ...process.env, TRAYBAY_HOME: home },
  stdio: ["ignore", "inherit", "inherit"],
});
let session;
let failed = false;

const css = async (selector) => (await wd("POST", `/session/${session}/elements`, { using: "css selector", value: selector })).map(idOf);
const click = async (id) => wd("POST", `/session/${session}/element/${id}/click`, {});
const keys = async (value) => wd("POST", `/session/${session}/actions`, { actions: [{ type: "key", id: "k", actions: [{ type: "keyDown", value }, { type: "keyUp", value }] }] });
const shot = async (name) => {
  const png = await wd("GET", `/session/${session}/screenshot`);
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, `webdriver-${process.platform}-${name}.png`), Buffer.from(png, "base64"));
};
// Found in the page itself, so every driver matches text the same way.
async function find(script, ...args) {
  const found = await wd("POST", `/session/${session}/execute/sync`, { script, args });
  return found ? idOf(found) : null;
}
const js = (script, ...args) => wd("POST", `/session/${session}/execute/sync`, { script, args });
const heading = () => js("return document.querySelector('h1')?.textContent.trim() ?? null;");
async function rowFor(name) {
  return find("return [...document.querySelectorAll('.app')].find((e) => e.textContent.includes(arguments[0])) || null;", name);
}
// Action labels name their app ("Stop Fake one"), so they are unique.
async function button(label) {
  return find("return [...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === arguments[0]) || null;", label);
}

// A switch by its label, in the settings or a panel: the checkbox itself.
const switchFor = (label) =>
  find("return [...document.querySelectorAll('label.toggle')].find((l) => l.querySelector('.text span')?.textContent.trim() === arguments[0])?.querySelector('input') || null;", label);
const checked = (label) =>
  js("return [...document.querySelectorAll('label.toggle')].find((l) => l.querySelector('.text span')?.textContent.trim() === arguments[0])?.querySelector('input')?.checked ?? null;", label);
const count = async (selector) => (await css(selector)).length;
async function openPanel(name) {
  const row = await until(`the row of ${name}`, () => rowFor(name));
  const main = idOf(await wd("POST", `/session/${session}/element/${row}/element`, { using: "css selector", value: ".app-main" }));
  await click(main);
  await until(`the panel of ${name}`, async () => (await heading()) === name);
}

async function step(name, fn) {
  const started = Date.now();
  try {
    await fn();
    console.log(`ok - ${name} (${Date.now() - started} ms)`);
  } catch (e) {
    failed = true;
    console.log(`not ok - ${name}: ${e.message}`);
    await shot(`failed-${name.replace(/\W+/g, "-")}`).catch(() => {});
    throw e;
  }
}

try {
  await until("tauri-driver", () => fetch(`${DRIVER}/status`).then((r) => r.ok), 20000);
  session = (await wd("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application: app, args: ["--show"] } } } })).sessionId;

  await step("the window shows a row per app, the app's own icon and N8 Tray itself", async () => {
    await until("both rows", async () => (await rowFor("Fake one")) && (await rowFor("Fake two"))).catch(async (e) => {
      // Why not: ask the host through the window's own IPC.
      const probe = await wd("POST", `/session/${session}/execute/async`, {
        script:
          "const done = arguments[arguments.length - 1]; window.__TAURI_INTERNALS__.invoke('get_snapshot').then((s) => done(s ? 'snapshot: ' + s.apps.length + ' apps, ' + s.headline : 'no snapshot yet'), (err) => done('invoke failed: ' + err));",
        args: [],
      }).catch((err) => `probe failed: ${err.message}`);
      throw new Error(`${e.message} (${probe})`);
    });
    const icons = await css(".app img");
    if (icons.length < 2) throw new Error(`expected the app's icon and N8 Tray's, found ${icons.length} images`);
    if (!(await rowFor("N8 Tray"))) throw new Error("no row for N8 Tray itself");
    await shot("hub");
  });

  await step("an app that starts with N8 Tray runs and offers Stop", async () => {
    await until("Fake one to run", async () => button("Stop Fake one"), 45000);
  });

  await step("Start in a row starts the app; Stop stops it", async () => {
    await click(await until("Start Fake two", () => button("Start Fake two")));
    await until("Fake two to run", async () => button("Stop Fake two"), 45000);
    await until("Stop enabled", async () => (await js("return [...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Stop Fake two')?.disabled ?? null;")) === false);
    await click(await button("Stop Fake two"));
    await until("Fake two to stop", async () => button("Start Fake two"), 45000);
  });

  await step("a row opens its panel; Escape comes back", async () => {
    const row = await rowFor("Fake one");
    const main = idOf(await wd("POST", `/session/${session}/element/${row}/element`, { using: "css selector", value: ".app-main" }));
    await click(main);
    await until("the panel", async () => (await heading()) === "Fake one");
    await until("its processes", async () => (await css("table")).length > 0, 20000);
    await shot("panel");
    await keys(""); // Escape
    await until("the hub", async () => (await heading()) === "N8 Tray");
  });

  await step("status details open from the status card", async () => {
    await click((await css(".status"))[0]);
    await until("the details", async () => (await heading()) === "Status details");
    await shot("details");
    await keys("");
  });

  await step("a panel's Pinned switch moves an app behind the more line; All apps pins it back", async () => {
    await openPanel("Fake two");
    await click(await until("the Pinned switch", () => switchFor("Pinned")));
    await until("it to be unpinned", async () => (await checked("Pinned")) === false);
    await keys("\uE00C"); // Escape
    await until("the hub", async () => (await heading()) === "N8 Tray");
    await until("the more line", async () => (await count(".more-line")) === 1);
    if (await rowFor("Fake two")) throw new Error("Fake two is still in the main view");
    if (!(await rowFor("Fake one"))) throw new Error("Fake one left the main view");
    const words = await js("return document.querySelector('.more-line').textContent.trim();");
    if (!/^1 more/.test(words)) throw new Error(`the more line says "${words}"`);
    await shot("hub-more");
    await click((await css(".more-line"))[0]);
    await until("All apps", async () => (await heading()) === "All apps");
    await until("both groups", async () => (await count(".group")) === 2);
    await shot("apps");
    // Drawn only on hover or focus: the keyboard presses it, as it also does for a screen reader.
    await until("Pin Fake two", () => button("Pin Fake two"));
    await js("[...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Pin Fake two').focus();");
    await keys("\uE007"); // Enter
    await until("one group", async () => (await count(".group")) === 1);
    await until("Unpin Fake two", () => button("Unpin Fake two"));
    await keys("\uE00C");
    await until("the hub", async () => (await heading()) === "N8 Tray");
    await until("Fake two back in the main view", () => rowFor("Fake two"));
    if ((await count(".more-line")) !== 0) throw new Error("the more line is still there");
  });

  await step("Compact makes one line per app; the window height has three choices", async () => {
    await click((await css("button[aria-label='Settings']"))[0]);
    await until("the settings", async () => (await heading()) === "Settings");
    await click(await until("the Compact switch", () => switchFor("Compact")));
    await until("it on", async () => (await checked("Compact")) === true);
    await shot("settings-window");
    await keys("\uE00C");
    await until("the hub", async () => (await heading()) === "N8 Tray");
    await until("compact rows", async () => (await count(".app.compact")) >= 3);
    await shot("hub-compact");
    await click((await css("button[aria-label='Settings']"))[0]);
    await until("the settings", async () => (await heading()) === "Settings");
    const pressed = (name) => js("return [...document.querySelectorAll('.height .small-btn')].find((b) => b.textContent.trim() === arguments[0])?.getAttribute('aria-pressed') ?? null;", name);
    if ((await pressed("Short")) !== "true") throw new Error("Short is not chosen by default");
    for (const name of ["Medium", "Tall", "Short"]) {
      await click(await find("return [...document.querySelectorAll('.height .small-btn')].find((b) => b.textContent.trim() === arguments[0]) || null;", name));
      await until(`${name} chosen`, async () => (await pressed(name)) === "true");
    }
    await click(await switchFor("Compact"));
    await until("it off", async () => (await checked("Compact")) === false);
    await keys("\uE00C");
    await until("the hub", async () => (await heading()) === "N8 Tray");
    await until("normal rows", async () => (await count(".app.compact")) === 0);
  });

  await step("a panel's memory warning is off until set, then offers its values", async () => {
    await openPanel("Fake one");
    if ((await checked("Memory warning")) !== false) throw new Error("the memory warning is not off by default");
    if ((await count(".choices")) !== 0) throw new Error("choices show while it is off");
    await click(await switchFor("Memory warning"));
    await until("it on", async () => (await checked("Memory warning")) === true);
    await until("its choices", async () => (await count(".choices .small-btn")) >= 5);
    await until("1 GB chosen", async () => (await js("return document.querySelector(\".choices .small-btn[aria-pressed='true']\")?.textContent.trim() ?? null;")) === "1 GB");
    await shot("panel-memory-warning");
    await click(await find("return [...document.querySelectorAll('.choices .small-btn')].find((b) => b.textContent.trim() === '500 MB') || null;"));
    await until("500 MB chosen", async () => (await js("return document.querySelector(\".choices .small-btn[aria-pressed='true']\")?.textContent.trim() ?? null;")) === "500 MB");
    await click(await switchFor("Memory warning"));
    await until("it off", async () => (await checked("Memory warning")) === false);
    await keys("\uE00C");
    await until("the hub", async () => (await heading()) === "N8 Tray");
  });

  await step("the window is 380 CSS pixels wide", async () => {
    const width = await wd("POST", `/session/${session}/execute/sync`, { script: "return window.innerWidth", args: [] });
    if (Math.abs(width - 380) > 1) throw new Error(`width ${width}`);
  });
} catch (e) {
  failed = true;
  if (!String(e.message).startsWith("Timed out")) console.error(e);
} finally {
  if (session) await wd("DELETE", `/session/${session}`).catch(() => {});
  driver.kill();
  // The fake apps were started by N8 Tray and keep running: end them.
  spawn(app, ["--exit"], { env: { ...process.env, TRAYBAY_HOME: home }, stdio: "ignore" });
  await sleep(1500);
}
process.exit(failed ? 1 : 0);
