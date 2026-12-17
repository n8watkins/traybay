// The web demo in headless Chromium, as a visitor uses it: every scene by
// the page's `set_scene` and by real clicks on the canvas, the controls that
// need Traybay on Windows saying so, the looks, and no console error. Also
// checks that the demo is built on the app's own Slint stack.
//
// Run after ./build-web-demo.sh: `npm test` (DEMO_PORT picks the port, any
// free one by default; DEMO_PICTURES names a folder for a picture of each
// step).
import { after, before, describe, test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { serve } from "./serve.mjs";

const DEMO = fileURLToPath(new URL("..", import.meta.url));
// A fixed default port collided with other servers on the same machine.
const PORT = Number(process.env.DEMO_PORT ?? 0);
/** The address `server` listens on. */
const address = (server) => `http://127.0.0.1:${server.address().port}/`;
const PICTURES = process.env.DEMO_PICTURES;

/** Every `name` in a Cargo.lock, with its versions. */
function lockVersions(path) {
  const versions = new Map();
  const text = readFileSync(path, "utf8");
  for (const m of text.matchAll(/\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"/g)) {
    if (!versions.has(m[1])) versions.set(m[1], new Set());
    versions.get(m[1]).add(m[2]);
  }
  return versions;
}

/** The `slint = { version = "..." ...` requirement of a Cargo.toml. */
function slintRequirement(path) {
  const m = readFileSync(path, "utf8").match(/^slint = \{ version = "([^"]+)"/m);
  assert.ok(m, `${path} names slint`);
  return m[1];
}

describe("the demo's crates", () => {
  test("Slint is the version the app pins", () => {
    assert.equal(
      slintRequirement(`${DEMO}Cargo.toml`),
      slintRequirement(`${DEMO}../native/Cargo.toml`),
    );
  });

  test("every crate the demo shares with the app is at the app's version", () => {
    const app = lockVersions(`${DEMO}../native/Cargo.lock`);
    const demo = lockVersions(`${DEMO}Cargo.lock`);
    assert.ok(demo.has("slint") && demo.has("i-slint-core"), "the demo's lock has Slint");
    const differ = [];
    for (const [name, versions] of demo) {
      if (!app.has(name)) continue; // the demo's own: FemtoVG, wasm-bindgen, ...
      for (const v of versions) {
        if (!app.get(name).has(v)) differ.push(`${name} ${v} (the app has ${[...app.get(name)].join(", ")})`);
      }
    }
    assert.deepEqual(differ, [], "native-web-demo/Cargo.lock differs from native/Cargo.lock");
  });
});

describe("the demo in a browser", () => {
  let server;
  let browser;
  let page;
  const errors = [];
  let step = 0;

  before(async () => {
    server = await serve(`${DEMO}www`, PORT);
    browser = await chromium.launch({
      headless: true,
      // A real 2x screen: Playwright's emulated scale alone leaves winit's
      // canvas at 1x.
      args: ["--mute-audio", "--force-device-scale-factor=2"],
    });
    const context = await browser.newContext({
      viewport: { width: 440, height: 860 },
      deviceScaleFactor: 2,
      colorScheme: "light",
    });
    page = await context.newPage();
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(address(server));
    await page.waitForSelector("#canvas[data-ready=true]", { timeout: 60_000 });
    if (PICTURES) mkdirSync(PICTURES, { recursive: true });
  });

  after(async () => {
    await browser?.close();
    server?.close();
  });

  const canvas = () => page.locator("#canvas");
  const state = () => canvas().evaluate((c) => ({ ...c.dataset, height: c.clientHeight }));
  /** Waits until the canvas's data says `want` (a subset). */
  const until = async (want, what) => {
    try {
      await page.waitForFunction(
        (w) => {
          const d = document.getElementById("canvas").dataset;
          return Object.entries(w).every(([k, v]) => d[k] === v);
        },
        want,
        // Generous: on a busy machine a page took over 5 s to arrive.
        { timeout: 15_000 },
      );
    } catch {
      assert.fail(`${what}: wanted ${JSON.stringify(want)}, have ${JSON.stringify(await state())}`);
    }
  };
  const picture = async (name) => {
    step += 1;
    if (!PICTURES) return;
    await page.waitForTimeout(300);
    await canvas().screenshot({ path: `${PICTURES}/${String(step).padStart(2, "0")}-${name}.png` });
  };
  /** A real click at (x, y) in the window's logical pixels; `y` below 0 counts from the bottom. */
  const click = async (x, y) => {
    if (y < 0) await settled();
    const box = await canvas().boundingBox();
    const top = y < 0 ? box.height + y : y;
    await page.mouse.click(box.x + x, box.y + top);
    await page.waitForTimeout(250);
  };
  const wheel = async (dy) => {
    const box = await canvas().boundingBox();
    await page.mouse.move(box.x + 190, box.y + 250);
    await page.mouse.wheel(0, dy);
    await page.waitForTimeout(400);
  };
  /** `set_scene`, as the page calls it. */
  const scene = async (id) => {
    await page.evaluate(async (s) => (await import("./pkg/traybay_web_demo.js")).set_scene(s), id);
    await settled();
  };
  /** Until the canvas keeps its height: the demo sets it after a frame
   * (Compact rows change it), and a click measured from the bottom needs
   * the new height. */
  const settled = async () => {
    let last = -1;
    for (let i = 0; i < 40; i++) {
      await page.waitForTimeout(100);
      const { height } = await state();
      if (height === last) return;
      last = height;
    }
  };
  /** A control that needs Traybay on Windows: its tip says so. */
  const saysWindows = async (what, words) => {
    await until({ tip: `On Windows, this ${words}.` }, what);
  };

  // Every scene in scenes.json, with the view it shows and whether its rows
  // are compact.
  const SCENES = JSON.parse(readFileSync(`${DEMO}scenes.json`, "utf8")).scenes;

  test("starts on the hub, in the browser's look", async () => {
    assert.deepEqual(
      { scene: (await state()).scene, view: (await state()).view, look: (await state()).look },
      { scene: "hub", view: "hub", look: "system" },
    );
    await picture("start");
  });

  test("set_scene shows every scene", async () => {
    for (const { id, view, compact } of SCENES) {
      await scene(id);
      await until({ scene: id, view }, `scene ${id}`);
      await page.waitForTimeout(200);
      // One height whatever shows: the Window height setting (400), 85% of
      // it with Compact rows.
      const { height } = await state();
      assert.equal(height, compact ? 340 : 400, `scene ${id} is ${height} px tall`);
      await picture(`scene-${id}`);
    }
    await scene("nonsense");
    await until({ scene: "hub", view: "hub" }, "an unknown scene shows the hub");
  });

  test("the page's buttons call set_scene and set_look", async () => {
    await page.click('#scenes button[data-scene="settings"]');
    await until({ scene: "settings", view: "settings" }, "the Settings button");
    for (const look of ["dark", "contrast", "light", "system"]) {
      await page.click(`#looks button[data-look="${look}"]`);
      await until({ look }, `the ${look} button`);
      await picture(`look-${look}`);
    }
    await page.evaluate(async () => (await import("./pkg/traybay_web_demo.js")).reset());
    await until({ scene: "hub", view: "hub" }, "reset");
  });

  test("real clicks reach every view, and the window keeps its height", async () => {
    await scene("hub");
    await until({ view: "hub" }, "hub");
    const tall = async (what) => assert.equal((await state()).height, 400, `${what}: the window's height`);
    // VoiceDock's row opens its card under it; the row closes it again.
    await click(160, 215);
    await until({ view: "panel" }, "a row opens the app's card");
    await tall("a card");
    await picture("click-card");
    await click(160, 215);
    await until({ view: "hub" }, "the row closes its card");
    // Lead Scraper's row: over its memory warning.
    await click(160, 117);
    await until({ view: "panel" }, "Lead Scraper's row");
    await picture("click-warning");
    await page.keyboard.press("Escape");
    await until({ view: "hub" }, "Escape closes the card");
    // The summary line and Traybay's own figures under it open nothing.
    await click(100, 57);
    await click(100, 75);
    await page.waitForTimeout(300);
    assert.equal((await state()).view, "hub", "the summary and Traybay's own figures are not buttons");
    // The pill opens the status layer, and closes it.
    await click(175, 26);
    await until({ view: "details" }, "the pill");
    await tall("the status layer");
    await picture("click-details");
    await click(175, 26);
    await until({ view: "hub" }, "the pill closes the status layer");
    // History, at the bottom, opens the Resource history page; 7 days; Done
    // leaves it, and so does Escape.
    await click(45, -20);
    await until({ view: "history" }, "History");
    await click(327, 68);
    await page.waitForTimeout(300);
    await tall("Resource history");
    await picture("click-history-week");
    await click(190, -21);
    await until({ view: "hub" }, "Done leaves the history");
    await click(45, -20);
    await until({ view: "history" }, "History again");
    await page.keyboard.press("Escape");
    await until({ view: "hub" }, "Escape leaves the history");
    // The hub is drawn on the next frame: a click sent before it would
    // land on the page that just left, which has no gear.
    await page.waitForTimeout(250);
    // Settings is a page: View's Compact and Normal, then About from its
    // version line.
    await click(318, 26);
    await until({ view: "settings" }, "the gear");
    await tall("Settings");
    await wheel(300);
    await click(130, 217);
    await page.waitForTimeout(300);
    await picture("click-compact-on");
    await click(190, -21);
    await until({ view: "hub" }, "Done, to a compact hub");
    await settled();
    assert.equal((await state()).height, 340, "the compact window's height");
    await picture("click-compact-hub");
    await click(318, 26);
    await until({ view: "settings" }, "the gear again");
    await wheel(300);
    await click(55, 211);
    await wheel(2000);
    await click(48, -55);
    await until({ view: "about" }, "the version line");
    await tall("About");
    await picture("click-about");
    // Done leaves About for Settings; the gear, pressed in there, leaves
    // Settings.
    await click(190, -21);
    await until({ view: "settings" }, "Done leaves About");
    await click(318, 26);
    await until({ view: "hub" }, "the pressed gear leaves Settings");
  });

  test("Start and Stop go through Starting and Stopping", async () => {
    await scene("hub");
    await until({ view: "hub" }, "hub");
    // N8 Commentary is stopped: Start.
    await click(336, 264);
    await picture("click-starting");
    await page.waitForTimeout(2000);
    await picture("click-started");
    // Lead Scraper runs: Stop.
    await click(335, 117);
    await picture("click-stopping");
    await page.waitForTimeout(1500);
    await picture("click-stopped");
  });

  test("what needs Traybay on Windows says so", async () => {
    await scene("hub");
    await until({ view: "hub" }, "hub");
    await click(116, -20);
    await saysWindows("Log", "opens Traybay's log");
    await picture("tip-log");
    await click(356, 26);
    await saysWindows("Close", "hides the window until you click Traybay in the tray");

    await scene("settings");
    await until({ view: "settings" }, "settings");
    await click(340, 102);
    await saysWindows("Start at sign-in", "stops Traybay starting when you sign in");
    // Check now sits under the Updates choice, below the first screen.
    await wheel(100);
    await click(66, 281);
    await saysWindows("Check now", "looks for a newer Traybay now");
    await picture("tip-check-now");
    await wheel(2000);
    await click(78, 279);
    await saysWindows("Settings file", "opens Traybay's folder, where its settings file is");
    await click(265, 279);
    await saysWindows("Reload settings", "reads Traybay's settings file again");
    await click(75, 311);
    await saysWindows("Tray folder", "opens Traybay's folder, where its settings file is");
    await click(243, 311);
    await saysWindows("Tray log", "opens Traybay's log");

    // An app's card: More unfolds its components, with their actions, and
    // its links.
    await scene("panel");
    await until({ view: "panel" }, "panel");
    await wheel(2000);
    await click(190, 275);
    await wheel(250);
    await click(64, 298);
    await saysWindows("an app's own action", 'asks VoiceDock to run "Start Piper"');
    await wheel(300);
    await click(60, 305);
    await saysWindows("an app's Settings link", "opens http://127.0.0.1:7477/settings in your browser");
    await click(229, 305);
    await saysWindows("an app's Log link", "opens C:\\apps\\voicedock\\logs");
    await picture("tip-app-log");

    await scene("update");
    await until({ view: "hub" }, "update");
    // The default, Install automatically: the update is kept ready, not offered.
    assert.match(
      (await state()).update,
      /^Traybay \d+\.\d+\.0 is ready\. It installs the next time Traybay starts$/,
    );
    await picture("update-ready");
    // The banner's Install now button.
    await click(316, 152);
    const { tip, update } = await state();
    assert.match(tip, /^On Windows, this installs Traybay \d+\.\d+\.0 now and starts it again\.$/);
    // The demo does not restart: the banner stays as it was.
    assert.match(update, /is ready\. It installs the next time Traybay starts$/);
    await scene("hub");
    await until({ view: "hub" }, "hub");
    assert.equal((await state()).update, "", "the plain hub has no update banner");
    await picture("tip-install");
  });

  test("Compact and Normal land the canvas on its new height in one step", async () => {
    await scene("settings");
    await until({ view: "settings" }, "settings");
    await wheel(300);
    /** The canvas's heights every frame for `ms`, from a click at (x, y):
     * the page starts counting before the click is sent. */
    const heights = async (x, y, ms) => {
      const box = await canvas().boundingBox();
      const seen = page.evaluate(
        (ms) =>
          new Promise((done) => {
            const seen = [];
            const end = performance.now() + ms;
            const frame = () => {
              seen.push(document.getElementById("canvas").clientHeight);
              if (performance.now() < end) requestAnimationFrame(frame);
              else done(seen);
            };
            requestAnimationFrame(frame);
          }),
        ms,
      );
      await page.mouse.click(box.x + x, box.y + y);
      return seen;
    };
    // A canvas resized each frame is blank each frame (Slint resets it and
    // draws on the next one), so the demo has one resize, not a glide.
    const between = (seen, a, b) => seen.filter((h) => h > Math.min(a, b) && h < Math.max(a, b));
    const down = await heights(130, 217, 600);
    assert.deepEqual(between(down, 400, 340), [], `Compact steps: ${down.join(" ")}`);
    assert.equal(down.at(-1), 340, `Compact ends at 340: ${down.join(" ")}`);
    await picture("land-compact");
    const up = await heights(55, 217, 600);
    assert.deepEqual(between(up, 340, 400), [], `Normal steps: ${up.join(" ")}`);
    assert.equal(up.at(-1), 400, `Normal ends at 400: ${up.join(" ")}`);
  });

  test("Copy status works in the browser", async () => {
    await scene("details");
    await until({ view: "details" }, "details");
    await click(293, 66);
    await page.waitForTimeout(300);
    await picture("copy-status");
  });

  test("no console errors", () => {
    assert.deepEqual(errors, []);
  });
});

describe("less motion", () => {
  test("the demo stands still when the browser asks for less motion", async () => {
    const server = await serve(`${DEMO}www`, PORT && PORT + 1);
    const browser = await chromium.launch({ headless: true, args: ["--mute-audio", "--force-device-scale-factor=2"] });
    try {
      const context = await browser.newContext({
        viewport: { width: 440, height: 860 },
        deviceScaleFactor: 2,
        reducedMotion: "reduce",
      });
      const page = await context.newPage();
      await page.goto(address(server));
      await page.waitForSelector("#canvas[data-ready=true]", { timeout: 60_000 });
      await page.waitForTimeout(500);
      const first = await page.locator("#canvas").screenshot();
      // Two readings later: nothing drifted.
      await page.waitForTimeout(4500);
      const later = await page.locator("#canvas").screenshot();
      assert.ok(first.equals(later), "the window changed with less motion asked for");
    } finally {
      await browser.close();
      server.close();
    }
  });
});
