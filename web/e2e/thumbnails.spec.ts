import type { Locator } from "@playwright/test";
import { expect, test } from "./fixtures";
import { FIX, entries, entry, modDetail, modKey, object } from "./mock";

/** Waits until an image has decoded, not only been inserted. */
const loaded = (img: Locator) =>
  expect.poll(() => img.evaluate((e) => (e as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);

test("objects in palette results show their thumbnail where they have one", async ({ page, visit }) => {
  await visit({ view: "home" });
  await page.keyboard.press("Control+p");
  await page.keyboard.type("trottco");
  const palette = page.getByRole("dialog", { name: "Go to anything" });
  const hit = palette.getByRole("option").filter({ hasText: object.name! }).first();
  await expect(hit.locator("img")).toHaveCount(1);
  await loaded(hit.locator("img"));
});

test("a package's object definitions and a mod's objects show their thumbnails", async ({ page, visit }) => {
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("/api/thumbnail")) asked.push(new URL(r.url()).searchParams.get("key")!);
  });
  const objd = entry(3, "OBJD", 0x41a9, 200, object.name);
  await page.route("**/api/entries?*", (route) =>
    route.fulfill({ json: { ...entries, total: 4, items: [...entries.items, objd] } }),
  );
  await page.route("**/api/mods/package?*", (route) => {
    const detail = modDetail(FIX);
    return route.fulfill({
      json: { ...detail, adds: [...detail.adds, modKey({ key: object.key, name: object.name })] },
    });
  });

  await visit({ view: "package", path: FIX, tab: "resources" });
  const grid = page.getByRole("grid", { name: "Resources" });
  await expect(grid.getByRole("row").filter({ hasText: "OBJD" }).locator("img")).toHaveCount(1);
  // Only the object definition asks for a thumbnail.
  expect(asked).toEqual([object.key]);

  await visit({ view: "package", path: FIX });
  const adds = page.getByRole("region", { name: "Adds" });
  const row = adds.getByRole("row").filter({ hasText: object.name! });
  // Thumbnails load as their rows come into view.
  await row.scrollIntoViewIfNeeded();
  await loaded(row.locator("img"));
  await expect(adds.locator("img")).toHaveCount(1);
});
