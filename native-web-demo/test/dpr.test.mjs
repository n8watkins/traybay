// The web demo on screens whose pixel ratio is not 1: a phone (2.625), a
// Retina or 125% Windows display (1.25, 1.5, 2, 3). A visitor's browser
// gives the canvas a drawing buffer of its CSS size times that ratio, and the
// window is drawn at that scale, so a buffer of 380 x 400 pixels shows the
// window about 2.6 times too large and cropped.
//
// Each ratio runs on two pages: our own www/index.html, and a bare host page
// with only `<canvas id="canvas">` and the module import, as the website's
// loader may have it (no width or height attributes, none of the CSS
// overrides index.html carries). Run after ./build-web-demo.sh.
//
// DEMO_PICTURES names a folder for a picture of each ratio and page.
import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { serve } from "./serve.mjs";

const DEMO = fileURLToPath(new URL("..", import.meta.url));
const PICTURES = process.env.DEMO_PICTURES;
const RATIOS = [1, 1.25, 1.5, 2, 2.625, 3];

/** A host page with only the canvas and the import: no CSS, no overrides. */
const bare = (attrs) => `<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>bare</title></head>
<body style="margin:0">
<canvas id="canvas"${attrs}></canvas>
<script type="module">
  import init from "./pkg/traybay_web_demo.js";
  try { await init(); } catch (e) {
    if (!String(e).includes("Using exceptions for control flow")) throw e;
  }
</script>
</body></html>`;

const HOSTS = {
  "/bare.html": bare(""),
  // The website reported this one: the markup's own size, no CSS.
  "/bare-attrs.html": bare(' width="380" height="400"'),
  // The website's own harness: size in the markup and inline, and the CSS
  // overrides index.html has.
  "/harness.html": bare(' width="380" height="400" style="width:380px;height:400px"').replace(
    "<body",
    "<style>#canvas{min-width:0!important;min-height:0!important;max-width:none!important;max-height:none!important}</style><body",
  ),
};

/** Opens `path` at pixel ratio `ratio` in headless, muted Chromium; resolves
 * to what the visitor sees of the canvas. */
async function visit(server, path, ratio, name, forced = true) {
  const browser = await chromium.launch({
    headless: true,
    args: forced ? ["--mute-audio", `--force-device-scale-factor=${ratio}`] : ["--mute-audio"],
  });
  try {
    const context = await browser.newContext({
      viewport: { width: 440, height: 860 },
      deviceScaleFactor: ratio,
      colorScheme: "light",
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`http://127.0.0.1:${server.address().port}${path}`);
    await page.waitForSelector("#canvas[data-ready=true]", { timeout: 60_000 });
    await page.waitForTimeout(800);
    const canvas = page.locator("#canvas");
    const metrics = await canvas.evaluate((c) => ({
      dpr: window.devicePixelRatio,
      cssWidth: c.getBoundingClientRect().width,
      cssHeight: c.getBoundingClientRect().height,
      width: c.width,
      height: c.height,
    }));
    const png = await canvas.screenshot();
    if (PICTURES) {
      mkdirSync(PICTURES, { recursive: true });
      await canvas.screenshot({ path: `${PICTURES}/${name}${forced ? "" : "-emulated"}-dpr${ratio}.png` });
    }
    // A click lands where it looks: the hub's row opens its card.
    await page.mouse.click(
      (await canvas.boundingBox()).x + 160,
      (await canvas.boundingBox()).y + 215,
    );
    await page.waitForFunction(
      () => document.getElementById("canvas").dataset.view === "panel",
      null,
      { timeout: 5_000 },
    ).catch(() => {});
    const view = await canvas.evaluate((c) => c.dataset.view);
    return { metrics, png, view, errors, page };
  } finally {
    await browser.close();
  }
}

/** The screenshot `png` as a width x height grayscale list, drawn by the
 * browser itself (no image library), scaled to `w` x `h`. */
async function gray(png, w, h) {
  const browser = await chromium.launch({ headless: true, args: ["--mute-audio"] });
  try {
    const page = await browser.newPage();
    return await page.evaluate(
      async ([b64, w, h]) => {
        const img = new Image();
        img.src = `data:image/png;base64,${b64}`;
        await img.decode();
        const c = new OffscreenCanvas(w, h);
        const g = c.getContext("2d");
        g.drawImage(img, 0, 0, w, h);
        const d = g.getImageData(0, 0, w, h).data;
        const out = [];
        for (let i = 0; i < d.length; i += 4) out.push((d[i] + d[i + 1] + d[i + 2]) / 3);
        return out;
      },
      [png.toString("base64"), w, h],
    );
  } finally {
    await browser.close();
  }
}

describe("the demo at other pixel ratios", () => {
  const pages = { "index": "/", "bare": "/bare.html", "bare-attrs": "/bare-attrs.html", "harness": "/harness.html" };
  const baseline = {};

  for (const [name, path] of Object.entries(pages)) {
    describe(`${name} page`, () => {
      let server;
      test("draws the window at 1x", async () => {
        server = await serve(`${DEMO}www`, 0, HOSTS);
        const one = await visit(server, path, 1, name);
        assert.deepEqual(one.errors, []);
        // The window at 1x is 380 x 400 CSS pixels, whatever the host page's CSS.
        assert.deepEqual(
          [one.metrics.cssWidth, one.metrics.cssHeight, one.metrics.width, one.metrics.height],
          [380, 400, 380, 400],
          "the canvas at 1x",
        );
        baseline[name] = one;
        server.close();
      });

      // On a real screen (Chromium told the scale), and as DevTools' device
      // mode and Playwright's `deviceScaleFactor` alone give it: the page's
      // pixel ratio changes but the browser's observers keep reporting 1x.
      const runs = RATIOS.filter((r) => r !== 1).flatMap((r) => [[r, true], [r, false]]);
      for (const [ratio, forced] of runs) {
        test(`draws the whole window at ${ratio}x${forced ? "" : " (emulated)"}, sharp, and clicks land`, async () => {
          const s = await serve(`${DEMO}www`, 0, HOSTS);
          try {
            const base = baseline[name];
            const got = await visit(s, path, ratio, name, forced);
            const { metrics: m } = got;
            assert.deepEqual(got.errors, []);
            assert.equal(m.dpr, ratio);
            // The window's logical size is the one at 1x.
            assert.equal(m.cssWidth, base.metrics.cssWidth, `CSS width at ${ratio}x`);
            assert.equal(m.cssHeight, base.metrics.cssHeight, `CSS height at ${ratio}x`);
            // The drawing buffer has one pixel per device pixel.
            assert.ok(
              Math.abs(m.width - m.cssWidth * ratio) <= 1,
              `buffer width ${m.width} for ${m.cssWidth} CSS px at ${ratio}x`,
            );
            assert.ok(
              Math.abs(m.height - m.cssHeight * ratio) <= 1,
              `buffer height ${m.height} for ${m.cssHeight} CSS px at ${ratio}x`,
            );
            // And it shows the same window: the picture scaled to 1x matches
            // the 1x picture (a zoomed, cropped window does not).
            const w = Math.round(m.cssWidth);
            const h = Math.round(m.cssHeight);
            const a = await gray(base.png, w, h);
            const b = await gray(got.png, w, h);
            let diff = 0;
            for (let i = 0; i < a.length; i++) diff += Math.abs(a[i] - b[i]);
            const mean = diff / a.length;
            assert.ok(mean < 6, `mean difference from the 1x picture is ${mean.toFixed(1)} of 255`);
            assert.equal(got.view, "panel", "a click on the hub's row opens its card");
          } finally {
            s.close();
          }
        });
      }
    });
  }
});
