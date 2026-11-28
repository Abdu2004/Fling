import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

const OUTPUT = path.resolve("../../docs/reports/screens");
const ROUTES = [
  "home",
  "send",
  "receive",
  "transfers",
  "history",
  "files",
  "sync",
  "settings",
] as const;
const WIDTHS = [
  { width: 390, height: 844, label: "phone" },
  { width: 820, height: 1180, label: "tablet" },
  { width: 1440, height: 1000, label: "desktop" },
] as const;

fs.mkdirSync(OUTPUT, { recursive: true });

async function assertNoOverflow(page: Page, label: string): Promise<void> {
  const sizes = await page.evaluate(() => ({
    inner: window.innerWidth,
    html: document.documentElement.scrollWidth,
    body: document.body.scrollWidth,
  }));
  expect(
    Math.max(sizes.html, sizes.body),
    `${label} scrolls horizontally (${JSON.stringify(sizes)})`,
  ).toBeLessThanOrEqual(sizes.inner + 1);
}

async function settle(page: Page): Promise<void> {
  await page.waitForLoadState("networkidle");
  await page.waitForTimeout(700);
}

async function openFiles(page: Page): Promise<void> {
  await page.goto("/?theme=dark#files");
  await expect(page.getByRole("heading", { name: "Files" })).toBeVisible();
  await page.getByRole("button").filter({ hasText: "Internal Storage" }).first().click();
  await expect(page.locator('[data-file-name="Downloads"]')).toBeVisible();
}

test.describe("responsive screenshots", () => {
  for (const viewport of WIDTHS) {
    for (const theme of ["dark", "light"] as const) {
      test(`${viewport.label} ${theme}`, async ({ browser }) => {
        test.setTimeout(120_000);
        const context = await browser.newContext({
          viewport: { width: viewport.width, height: viewport.height },
          colorScheme: theme,
        });
        const page = await context.newPage();

        for (const route of ROUTES) {
          await page.goto(`/?theme=${theme}#${route}`);
          await expect(page.locator("main h1").first()).toBeVisible();
          await settle(page);
          await assertNoOverflow(page, `${viewport.label}/${theme}/${route}`);
          await page.screenshot({
            path: path.join(OUTPUT, `${viewport.label}-${theme}-${route}.png`),
          });
        }

        // Explorer list and grid, both themes and the phone/desktop widths.
        if (viewport.label !== "tablet") {
          await openFiles(page);
          await page.getByRole("button").filter({ hasText: "Downloads" }).first().click();
          await expect(page.locator('[data-testid="file-entry"]').first()).toBeVisible();
          await settle(page);
          await assertNoOverflow(page, `${viewport.label}/${theme}/files-list`);
          await page.screenshot({
            path: path.join(OUTPUT, `${viewport.label}-${theme}-files-list.png`),
          });
          await page.getByRole("button", { name: "Switch to grid" }).click();
          await settle(page);
          await page.screenshot({
            path: path.join(OUTPUT, `${viewport.label}-${theme}-files-grid.png`),
          });
        }

        // Full-screen picker with tabs.
        await page.goto(`/?theme=${theme}#send`);
        await page.getByText("Pixel 9 Pro").first().click();
        await page.getByRole("button", { name: "Browse files" }).click();
        await expect(page.getByRole("dialog", { name: "Choose files" })).toBeVisible();
        await page.getByRole("button", { name: "Photos", exact: true }).click();
        await expect(page.locator('[data-testid="file-entry"]').first()).toBeVisible();
        await page.locator('[data-testid="file-entry"]').nth(0).click();
        await page.locator('[data-testid="file-entry"]').nth(1).click();
        await expect(page.getByText(/2 selected/)).toBeVisible();
        await settle(page);
        await assertNoOverflow(page, `${viewport.label}/${theme}/picker`);
        await page.screenshot({
          path: path.join(OUTPUT, `${viewport.label}-${theme}-picker.png`),
        });

        await context.close();
      });
    }
  }
});

test("selection survives tabs and sends from the tray", async ({ page }) => {
  await page.goto("/?theme=dark#send");
  await page.getByText("Pixel 9 Pro").first().click();
  await page.getByRole("button", { name: "Browse files" }).click();
  const picker = page.getByRole("dialog", { name: "Choose files" });
  await expect(picker).toBeVisible();

  await picker.getByRole("button", { name: "Photos", exact: true }).click();
  await expect(page.locator('[data-testid="file-entry"]').first()).toBeVisible();
  await page.locator('[data-testid="file-entry"]').nth(0).click();
  await expect(picker.getByText(/1 selected/)).toBeVisible();

  await picker.getByRole("button", { name: "Music", exact: true }).click();
  await expect(page.locator('[data-testid="file-entry"]').first()).toBeVisible();
  await page.locator('[data-testid="file-entry"]').nth(0).click();
  await expect(picker.getByText(/2 selected/)).toBeVisible();

  await picker.getByRole("button", { name: "Send", exact: true }).click();
  const sheet = page.getByRole("dialog", { name: "Send selection" });
  await expect(sheet).toBeVisible();
  await sheet.getByRole("button").filter({ hasText: "Pixel 9 Pro" }).click();
  await expect(page.getByRole("heading", { name: "Transfers" })).toBeVisible();
  await expect(page.getByText(/2 files?/).first()).toBeVisible();
});

test("10,000-file browsing performance", async ({ browser }) => {
  test.setTimeout(120_000);
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  const page = await context.newPage();
  await openFiles(page);
  await page.getByRole("button").filter({ hasText: "Downloads" }).first().click();
  await expect(page.locator('[data-testid="file-entry"]').first()).toBeVisible();
  await settle(page);

  const metrics = await page.evaluate(async () => {
    const before = (
      performance as Performance & { memory?: { usedJSHeapSize: number } }
    ).memory?.usedJSHeapSize;
    const frames: number[] = [];
    let previous = performance.now();
    for (let index = 0; index < 180; index += 1) {
      await new Promise<void>((resolve) =>
        requestAnimationFrame(() => {
          const now = performance.now();
          frames.push(now - previous);
          previous = now;
          resolve();
        }),
      );
      window.scrollBy(0, Math.round(120 + index * 3));
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
    const after = (
      performance as Performance & { memory?: { usedJSHeapSize: number } }
    ).memory?.usedJSHeapSize;
    const sorted = [...frames].sort((a, b) => a - b);
    const p = (value: number) => sorted[Math.floor((sorted.length - 1) * value)] ?? 0;
    return {
      screens: "files/Downloads",
      mockFiles: 10_008,
      renderedRows: document.querySelectorAll('[data-testid="file-entry"]').length,
      domNodes: document.querySelectorAll("*").length,
      frames: frames.length,
      avgFps: 1000 / (frames.reduce((sum, frame) => sum + frame, 0) / frames.length),
      p50FrameMs: p(0.5),
      p95FrameMs: p(0.95),
      worstFrameMs: Math.max(...frames),
      heapBeforeMb: before ? before / 1024 / 1024 : null,
      heapAfterMb: after ? after / 1024 / 1024 : null,
      heapDeltaMb: before && after ? (after - before) / 1024 / 1024 : null,
      heapAvailable: before !== undefined && after !== undefined,
      horizontalOverflow:
        Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) -
        window.innerWidth,
    };
  });

  fs.writeFileSync(
    path.resolve("../../docs/reports/files-perf.json"),
    `${JSON.stringify({ measuredAt: new Date().toISOString(), viewport: "1440x1000", ...metrics }, null, 2)}\n`,
  );
  console.info("[files-perf]", metrics);

  expect(metrics.renderedRows).toBeGreaterThan(0);
  expect(metrics.renderedRows).toBeLessThan(500);
  expect(metrics.domNodes).toBeLessThan(4_000);
  expect(metrics.p95FrameMs).toBeLessThan(50);
  expect(metrics.avgFps).toBeGreaterThan(30);
  expect(metrics.horizontalOverflow).toBeLessThanOrEqual(1);
  await context.close();
});
