import { expect, test } from "./fixtures";
import { FIX, entries } from "./mock";

test("a package of thousands of resources draws only the rows in view", async ({ page, visit }) => {
  const items = Array.from({ length: 5000 }, (_, i) => ({
    ...entries.items[0],
    idx: i,
    key: `plumb:STR#/7F2785FB/${(i + 1).toString(16).toUpperCase().padStart(8, "0")}`,
    instance: i + 1,
  }));
  await page.route("**/api/entries?*", (route) => route.fulfill({ json: { total: 5000, offset: 0, items } }));
  await visit({ view: "package", path: FIX, tab: "resources" });
  const grid = page.getByRole("grid", { name: "Resources" });
  await expect(grid.getByRole("row").first()).toBeVisible();
  expect(await grid.getByRole("row").count()).toBeLessThan(120);
  await expect(page.getByText("5,000 resources")).toBeVisible();
});

test("a mod's page says what it does, lists its resources by type, and its conflicts", async ({ page, visit }) => {
  await visit({ view: "package", path: FIX });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("heading", { name: "tv-fix" })).toBeVisible();
  await expect(editors).toContainText("Downloads/Fixes, load order 1");
  await expect(editors.getByRole("region", { name: "Adds" })).toBeVisible();
  const view = editors.getByRole("group", { name: "View" });
  await view.getByRole("button", { name: "Resources" }).click();
  await expect(page).toHaveURL(/tab=resources/);
  const grid = editors.getByRole("grid", { name: "Resources" });
  await expect(grid.getByRole("row")).toHaveCount(4);

  await editors.getByRole("combobox", { name: "Type" }).selectOption("STR#");
  await expect(grid.getByRole("row")).toHaveCount(3);
  await editors.getByRole("searchbox", { name: "Filter by name, type or key" }).fill("200");
  await expect(grid.getByRole("row")).toHaveCount(2);

  await grid.getByRole("row").nth(1).click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "STR#" })).toBeVisible();
  await expect(inspector).toContainText("80 bytes");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/key=plumb%3ASTR%23%2F7F2785FB%2F200/);

  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await view.getByRole("button", { name: "Conflicts" }).click();
  await expect(page).toHaveURL(/tab=conflicts/);
  await expect(editors.getByRole("region", { name: "Shared with other mods" })).toBeVisible();
  await editors.getByRole("button", { name: "Fixes" }).click();
  await expect(page).toHaveURL(/\/mods\?folder=Downloads%2FFixes$/);
});

test("resources show their names, and the filter finds them by name", async ({ page, visit }) => {
  await visit({ view: "package", path: FIX, tab: "resources" });
  const editors = page.getByRole("region", { name: "Editors" });
  const grid = editors.getByRole("grid", { name: "Resources" });
  await editors.getByRole("searchbox", { name: "Filter by name, type or key" }).fill("television");
  await expect(grid.getByRole("row")).toHaveCount(2);
  await grid.getByRole("row").nth(1).click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "Tuning - Television" })).toBeVisible();
  await expect(inspector).toContainText("BCON, resource 2 of the package");
});
