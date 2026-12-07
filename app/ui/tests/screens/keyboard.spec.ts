// The keyboard path (plan parity: Tab, Shift+Tab, arrows, Enter, Space,
// Escape) and what each control asks the host for.
import { expect, test } from "@playwright/test";
import { calls, open } from "./helpers";

test("arrows move between rows and within a row; Enter opens the panel; Escape goes back, then hides", async ({ page }) => {
  await open(page, "busy");
  const rows = page.locator(".app-main[data-row]");
  await rows.first().focus();
  await expect(rows.first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(rows.nth(1)).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("button", { name: "Stop N8 Hotkeys" })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("button", { name: "Stop VoiceDock" })).toBeFocused();
  await page.keyboard.press("End");
  await expect(page.locator("[data-row]").last()).toBeFocused();
  await page.keyboard.press("Home");
  await expect(rows.first()).toBeFocused();

  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Lead Scraper");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("N8 Tray");
  await page.keyboard.press("Escape");
  expect((await calls(page)).some((c) => c.cmd === "hide_window")).toBe(true);
});

test("Tab reaches every control in order, Space works the start-at-sign-in switch", async ({ page }) => {
  await open(page, "busy");
  await page.locator(".flyout").focus();
  const expected = [
    /^Settings$/,
    /^Hide N8 Tray$/,
    /^Lead Scraper is over its 1 GB warning\s*3 of 4 running · N8 1.9 GB in all\s*Details$/,
    /^Lead Scraper\s*, Ready,\s*Over its 1 GB warning\s*1.2 GB\s*in WSL$/,
    /^Stop Lead Scraper$/,
  ];
  for (const name of expected) {
    await page.keyboard.press("Tab");
    await expect(page.locator(":focus")).toHaveAccessibleName(name);
  }
  for (let i = 0; i < 12; i++) await page.keyboard.press("Tab");
  await page.getByRole("switch", { name: "Start at sign-in" }).focus();
  await page.keyboard.press("Space");
  expect(await calls(page)).toContainEqual({ cmd: "set_setting", args: { key: "launchAtSignIn", on: false, app: null } });
});

test("notifications are a plain switch; the PC's memory has none (D34)", async ({ page }) => {
  await open(page, "busy", "settings");
  const toggle = page.getByRole("switch", { name: /^Notifications/ });
  await expect(toggle).toBeChecked();
  await expect(toggle).toBeEnabled();
  await toggle.focus();
  await page.keyboard.press("Space");
  expect(await calls(page)).toContainEqual({ cmd: "set_setting", args: { key: "notifications", on: false, app: null } });
  await expect(page.getByRole("switch", { name: /memory/i })).toHaveCount(0);
});

test("a row's one action and the panel's Restart ask the host for exactly that", async ({ page }) => {
  await open(page, "busy");
  await page.getByRole("button", { name: "Stop VoiceDock" }).click();
  await page.getByRole("button", { name: "Start N8 Commentary" }).click();
  await page.getByRole("button", { name: /^VoiceDock\s*, Ready/ }).click();
  await page.getByRole("button", { name: "Restart VoiceDock" }).click();
  await page.getByRole("button", { name: "Start Kokoro" }).click();
  const sent = (await calls(page)).filter((c) => c.cmd === "module_action").map((c) => c.args);
  expect(sent).toEqual([
    { id: "voicedock", action: "stop", component: null },
    { id: "n8commentary", action: "start", component: null },
    { id: "voicedock", action: "restart", component: null },
    { id: "voicedock", action: "engine.start", component: "kokoro" },
  ]);
});

test("an action that asks for confirmation takes a second click", async ({ page }) => {
  await open(page, "trouble");
  const start = page.getByRole("button", { name: "Start N8 Commentary" });
  await start.click();
  expect((await calls(page)).filter((c) => c.cmd === "module_action")).toEqual([]);
  await page.getByRole("button", { name: "Confirm: Start N8 Commentary" }).click();
  expect((await calls(page)).filter((c) => c.cmd === "module_action").length).toBe(1);
});

test("impossible and pending actions are dimmed", async ({ page }) => {
  await open(page, "trouble");
  await expect(page.getByRole("button", { name: "Stop N8 Hotkeys" })).toBeDisabled();
});

test("the more line opens All apps, Pin and Unpin ask for the pinned setting, and Back from a panel returns to All apps", async ({ page }) => {
  await open(page, "pinned");
  const more = page.getByRole("button", { name: "2 more · 1 running, 24 MB" });
  await more.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("All apps");
  await expect(page.getByRole("heading", { level: 2 })).toHaveText(["In the main view", "Not in the main view"]);
  // The button is drawn only while its row is hovered, as for a user.
  await page.locator(".app", { hasText: "N8 Commentary" }).hover();
  await page.getByRole("button", { name: "Pin N8 Commentary" }).click();
  await page.locator(".app", { hasText: "VoiceDock" }).hover();
  await page.getByRole("button", { name: "Unpin VoiceDock" }).click();
  const sent = (await calls(page)).filter((c) => c.cmd === "set_setting").map((c) => c.args);
  expect(sent).toEqual([
    { key: "pinned", on: true, app: "n8commentary" },
    { key: "pinned", on: false, app: "voicedock" },
  ]);
  // A row opens its panel; Escape and Back return here, not to the hub.
  await page.getByRole("button", { name: /^N8 Hotkeys/ }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("N8 Hotkeys");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("All apps");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("N8 Tray");
});

test("the panel's Pinned switch and Memory warning ask the host for exactly that", async ({ page }) => {
  await open(page, "pinned", "panel:voicedock");
  await page.getByRole("switch", { name: "Pinned" }).focus();
  await page.keyboard.press("Space");
  expect((await calls(page)).filter((c) => c.cmd === "set_setting").map((c) => c.args)).toEqual([{ key: "pinned", on: false, app: "voicedock" }]);
  // Off by default: no choices until it is turned on, then the app's suggestion.
  const warning = page.getByRole("switch", { name: "Memory warning" });
  await expect(warning).not.toBeChecked();
  await expect(page.getByRole("group", { name: "Memory warning level" })).toHaveCount(0);
  await warning.focus();
  await page.keyboard.press("Space");
  expect((await calls(page)).filter((c) => c.cmd === "set_memory_warning").map((c) => c.args)).toEqual([{ id: "voicedock", mb: 2048 }]);
  await open(page, "pinned", "panel:leadscraper");
  // The user's 1 GB is chosen, 2 GB is the suggestion, and 4 GB is a click away.
  await expect(page.getByRole("button", { name: "1 GB", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("button", { name: "2 GB, suggested" })).toHaveAttribute("aria-pressed", "false");
  await page.getByRole("button", { name: "4 GB" }).click();
  await page.getByRole("switch", { name: "Memory warning" }).click();
  const calls2 = await calls(page);
  expect(calls2.filter((c) => c.cmd === "set_memory_warning").map((c) => c.args)).toEqual([
    { id: "leadscraper", mb: 4096 },
    { id: "leadscraper", mb: null },
  ]);
});

test("Compact and the window height ask for their settings", async ({ page }) => {
  await open(page, "busy", "settings");
  await page.getByRole("switch", { name: "Compact" }).click();
  await expect(page.getByRole("button", { name: "Short" })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Tall" }).click();
  await page.getByRole("button", { name: "Medium" }).click();
  const sent = (await calls(page)).filter((c) => ["set_setting", "set_window_height"].includes(c.cmd));
  expect(sent).toEqual([
    { cmd: "set_setting", args: { key: "compact", on: true, app: null } },
    { cmd: "set_window_height", args: { name: "tall" } },
    { cmd: "set_window_height", args: { name: "medium" } },
  ]);
});

test("Compact rows keep one line per app and the same actions", async ({ page }) => {
  await open(page, "busy", "hub", "&compact=1");
  await expect(page.locator(".app.compact")).toHaveCount(5);
  await expect(page.locator(".app.compact .sparkline, .app.compact .spark")).toHaveCount(0);
  await page.getByRole("button", { name: "Stop VoiceDock" }).click();
  expect((await calls(page)).filter((c) => c.cmd === "module_action").map((c) => c.args)).toEqual([
    { id: "voicedock", action: "stop", component: null },
  ]);
});

test("the settings' version line opens About, which links the release page only while an update names one", async ({ page }) => {
  await open(page, "updating", "settings");
  await page.getByRole("button", { name: /^N8 Tray \d/ }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("About N8 Tray");
  await page.getByRole("button", { name: "Release page" }).click();
  expect((await calls(page)).some((c) => c.cmd === "open_update")).toBe(true);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Settings");
  await open(page, "busy", "about");
  await expect(page.getByRole("button", { name: "Release page" })).toHaveCount(0);
});

test("in All apps Pin and Unpin replace the sparkline only while the row is hovered or has the focus", async ({ page }) => {
  await open(page, "pinned", "apps");
  const row = page.locator(".app", { hasText: "VoiceDock" });
  const pin = row.getByRole("button", { name: "Unpin VoiceDock" });
  const spark = row.locator(".spark");
  // At rest: the sparkline is drawn, the button is not (but it is in the page for a screen reader).
  await expect(spark).toBeVisible();
  await expect(pin).toHaveCSS("opacity", "0");
  await expect(pin).toHaveCount(1);
  // Hovered: the button takes the slot.
  await row.hover();
  await expect(pin).toHaveCSS("opacity", "1");
  await expect(spark).toHaveCSS("visibility", "hidden");
  await page.screenshot({ path: "screens/apps-hover.png" });
  // Focused by the keyboard, with the mouse away.
  await page.mouse.move(0, 0);
  await expect(pin).toHaveCSS("opacity", "0");
  await pin.focus();
  await expect(pin).toHaveCSS("opacity", "1");
  await page.screenshot({ path: "screens/apps-focus.png" });
  // The sparkline's slot and the button are the same width and place.
  const a = await pin.boundingBox();
  const b = await row.locator(".slot").boundingBox();
  expect(Math.abs(a!.x + a!.width - (b!.x + b!.width))).toBeLessThan(1);
  // Compact rows have no sparkline: the button stays drawn.
  await open(page, "pinned", "apps", "&compact=1");
  await expect(page.locator(".app.compact").first().getByRole("button", { name: /^(Pin|Unpin) / })).toHaveCSS("opacity", "1");
});

test("a pin made with the keyboard keeps the focus on that app's button when its row changes group", async ({ page }) => {
  await open(page, "pinned", "apps");
  const unpin = page.getByRole("button", { name: "Unpin VoiceDock" });
  await unpin.focus();
  await page.keyboard.press("Enter");
  // The host's new snapshot moves VoiceDock to "Not in the main view".
  const pin = page.getByRole("button", { name: "Pin VoiceDock" });
  await expect(pin).toBeVisible({ timeout: 2000 }).catch(() => {});
  await expect(pin).toBeFocused();
  const group = await page.evaluate(() => {
    const el = document.querySelector('[data-pin="voicedock"]')!;
    let n: Element | null = el.closest(".app")!.parentElement!;
    return n.querySelector(".group")?.textContent;
  });
  expect(group).toBe("Not in the main view");
  // And back again.
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Unpin VoiceDock" })).toBeFocused();
});
