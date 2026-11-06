import { expect, test } from "@playwright/test";
import { FIX, mockDaemon, object } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("mods list in load order, and a mod shows what it shares and which copy wins", async ({ page }) => {
  await page.goto("/mods#token=test");
  const editors = page.getByRole("region", { name: "Editors" });
  const table = editors.getByRole("table", { name: "Mods" });
  await expect(table.getByRole("row")).toHaveCount(3);
  await expect(table.getByRole("row", { name: /tv-fix/ })).toContainText("1 shared, 1 differ");
  await editors.getByRole("button", { name: "Over the game" }).click();
  await expect(table.getByRole("row")).toHaveCount(2);
  await table.getByRole("button", { name: "tv-fix" }).click();
  await expect(page).toHaveURL(/\/mods\?path=.*tv-fix\.package$/);

  await expect(editors.getByRole("region", { name: "Shares keys with" })).toContainText("tv-set1 key, wins 0");
  const shared = editors.getByRole("region", { name: "Shared with other mods" });
  await expect(shared).toContainText("loses to tv-set");
  await expect(shared).not.toContainText("tv-screen");
  await shared.getByRole("checkbox", { name: "Show 1 identical to the copy beneath" }).check();
  await expect(shared).toContainText("tv-screen");

  await page.getByRole("contentinfo").getByRole("button", { name: "1 conflict" }).click();
  await expect(page.getByRole("list", { name: "Problems" })).toContainText("Tuningloses to tv-set");
  await expect(editors.getByRole("region", { name: "Over the game" })).toContainText("in use");
  await expect(editors.getByRole("region", { name: "Adds" })).toContainText("Fix strings");

  await editors.getByRole("region", { name: "Over the game" }).getByRole("button", { name: "Compare" }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3ASTR%23.*&b=plumb%3ASTR%23.*c{32}$/);
  await expect(editors.getByRole("region", { name: "Differences" })).toContainText("Watch Movie Now");
});

test("conflicts list the keys whose copies differ, identical ones on request", async ({ page }) => {
  await page.goto("/mods#token=test");
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("button", { name: "Conflicts" }).click();
  await expect(page).toHaveURL(/\/mods\?show=conflicts$/);
  const table = editors.getByRole("table", { name: "Conflicts" });
  await expect(table.getByRole("row")).toHaveCount(2);
  await expect(table).toContainText("Tuning");
  await expect(table).toContainText("Also in the game");
  await page.getByRole("contentinfo").getByRole("button", { name: "1 conflict" }).click();
  await expect(page.getByRole("list", { name: "Problems" })).toContainText("tv-set hides tv-fix");
  await editors.getByRole("checkbox", { name: "Show 1 with identical copies" }).check();
  await expect(table.getByRole("row")).toHaveCount(3);
  await table.getByRole("button", { name: "Compare" }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3ABCON.*b{32}&b=plumb%3ABCON.*d{32}$/);
  await expect(editors.getByRole("region", { name: "Differences" })).toContainText("values = [1, 2]");
});

test("an object from a mod names its package, which opens in the Mods tab", async ({ page }) => {
  await page.route("**/api/object?*", (route) =>
    route.fulfill({ json: { ...object, layer: "user", pack: "", package: FIX } }),
  );
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}#token=test`);
  await page.getByRole("region", { name: "Identity" }).getByRole("button", { name: "tv-fix" }).click();
  await expect(page).toHaveURL(/\/mods\?path=.*tv-fix\.package$/);
});

test("the Browser lists the mods that lose keys to others", async ({ page }) => {
  await page.goto("/#token=test");
  const browser = page.getByRole("region", { name: "Mods" });
  await browser.getByRole("button", { name: /^tv-fix/ }).click();
  await expect(page).toHaveURL(/\/mods\?path=.*tv-fix\.package$/);
  await browser.getByRole("button", { name: /^All mods/ }).click();
  await expect(page).toHaveURL(/\/mods$/);
});
