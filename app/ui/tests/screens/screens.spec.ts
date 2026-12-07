// Every view of the window, light and dark, and the hub in High Contrast:
// pictures in screens/ for review at each pull request (the replacement for
// the PowerShell tray's -Render), each checked for script errors, sideways
// overflow and accessibility.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { expectNoSidewaysOverflow, open } from "./helpers";

const views: [string, string][] = [
  ["busy", "hub"],
  ["busy", "panel:voicedock"],
  ["busy", "panel:leadscraper"],
  ["busy", "details"],
  ["busy", "settings"],
  ["busy", "history"],
  ["pinned", "hub"],
  ["pinned", "apps"],
  ["busy", "apps"],
  ["busy", "about"],
  ["updating", "about"],
  ["pinned", "panel:voicedock"],
  ["pinned", "panel:leadscraper"],
  ["trouble", "hub"],
  ["trouble", "panel:voicedock"],
  ["healthy", "hub"],
  ["empty", "hub"],
  ["trouble", "settings"],
  ["updating", "hub"],
  ["updateFailed", "hub"],
];

for (const scheme of ["light", "dark"] as const) {
  for (const [fixture, view] of views) {
    test(`${fixture} ${view} ${scheme}`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: scheme });
      // The whole view: the window's height limit has its own pictures below.
      const { errors } = await open(page, fixture, view, "&height=whole");
      await expectNoSidewaysOverflow(page);
      await page.screenshot({ path: `screens/${fixture}-${view.replace(":", "-")}-${scheme}.png` });
      const scan = await new AxeBuilder({ page }).analyze();
      expect(scan.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
      expect(errors).toEqual([]);
    });
  }
}

// Compact rows (D35): the same views with one line per app.
const compact: [string, string][] = [
  ["busy", "hub"],
  ["trouble", "hub"],
  ["pinned", "hub"],
  ["pinned", "apps"],
  ["compactTall", "hub"],
  ["busy", "settings"],
];
for (const scheme of ["light", "dark"] as const) {
  for (const [fixture, view] of compact) {
    test(`${fixture} ${view} compact ${scheme}`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: scheme });
      const { errors } = await open(page, fixture, view, "&compact=1&height=whole");
      await expectNoSidewaysOverflow(page);
      await page.screenshot({ path: `screens/${fixture}-${view.replace(":", "-")}-compact-${scheme}.png` });
      const scan = await new AxeBuilder({ page }).analyze();
      expect(scan.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
      expect(errors).toEqual([]);
    });
  }
}

// The window's height limit (D35): the window stops growing there and the
// list scrolls, with the header and the bottom bar kept in view.
for (const [height, px] of [["short", 400], ["medium", 500], ["tall", 600]] as const) {
  test(`the ${height} window stops at ${px} px and scrolls its list`, async ({ page }) => {
    const { errors } = await open(page, "compactTall", "hub", `&compact=0&height=${height}`);
    const size = page.viewportSize()!;
    expect(size.height).toBe(px);
    const body = page.locator(".flyout-body");
    expect(await body.evaluate((e) => e.scrollHeight > e.clientHeight)).toBe(true);
    await expect(page.locator(".head")).toBeInViewport();
    await expect(page.locator(".foot")).toBeInViewport();
    await page.screenshot({ path: `screens/limit-${height}.png` });
    expect(errors).toEqual([]);
  });
}

for (const [fixture, view] of [["busy", "hub"], ["trouble", "hub"], ["busy", "panel:voicedock"], ["busy", "settings"]]) {
  test(`${fixture} ${view} high contrast`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: "dark", forcedColors: "active" });
    const { errors } = await open(page, fixture, view);
    await expectNoSidewaysOverflow(page);
    await page.screenshot({ path: `screens/${fixture}-${view.replace(":", "-")}-contrast.png` });
    expect(errors).toEqual([]);
  });
}
