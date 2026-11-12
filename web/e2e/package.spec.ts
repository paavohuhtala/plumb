import { expect, test } from "./fixtures";
import { FIX, entries } from "./mock";

test("a package of thousands of resources draws only the rows in view", async ({ page, visit, packagePage }) => {
  const items = Array.from({ length: 5000 }, (_, i) => ({
    ...entries.items[0],
    idx: i,
    key: `plumb:STR#/7F2785FB/${(i + 1).toString(16).toUpperCase().padStart(8, "0")}`,
    instance: i + 1,
  }));
  await page.route("**/api/entries?*", (route) => route.fulfill({ json: { total: 5000, offset: 0, items } }));
  await visit({ view: "package", path: FIX, tab: "resources" });
  const grid = packagePage.resources;
  await expect(grid.rows.first()).toBeVisible();
  expect(await grid.rows.count()).toBeLessThan(120);
  await expect(page.getByText("5,000 resources")).toBeVisible();
});

test("a mod's page says what it does, lists its resources by type, and its conflicts", async ({
  page,
  visit,
  editors,
  inspector,
  packagePage,
}) => {
  await visit({ view: "package", path: FIX });
  await expect(editors.heading("tv-fix")).toBeVisible();
  await expect(editors.locator).toContainText("Downloads/Fixes, load order 1");
  await expect(editors.region("Adds")).toBeVisible();
  await packagePage.show("Resources");
  await expect(page).toHaveURL(/tab=resources/);
  const grid = packagePage.resources;
  await expect(grid.rows).toHaveCount(3);

  await packagePage.type.selectOption("STR#");
  await expect(grid.rows).toHaveCount(2);
  await packagePage.filter.fill("200");
  await expect(grid.rows).toHaveCount(1);

  await grid.rows.first().click();
  await expect(inspector.heading("STR#")).toBeVisible();
  await expect(inspector.locator).toContainText("80 bytes");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/key=plumb%3ASTR%23%2F7F2785FB%2F200/);

  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await packagePage.show("Conflicts");
  await expect(page).toHaveURL(/tab=conflicts/);
  await expect(editors.region("Shared with other mods")).toBeVisible();
  await editors.locator.getByRole("button", { name: "Fixes" }).click();
  await expect(page).toHaveURL(/\/mods\?folder=Downloads%2FFixes$/);
});

test("resources show their names, and the filter finds them by name", async ({ visit, inspector, packagePage }) => {
  await visit({ view: "package", path: FIX, tab: "resources" });
  const grid = packagePage.resources;
  await packagePage.filter.fill("television");
  await expect(grid.rows).toHaveCount(1);
  await grid.rows.first().click();
  await expect(inspector.heading("Tuning - Television")).toBeVisible();
  await expect(inspector.locator).toContainText("BCON, resource 2 of the package");
});
