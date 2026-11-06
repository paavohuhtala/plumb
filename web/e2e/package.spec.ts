import { expect, test } from "@playwright/test";
import { FIX, mockDaemon } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("a mod's package lists its resources by type, and says what the mod does", async ({ page }) => {
  await page.goto(`/package?path=${encodeURIComponent(FIX)}#token=test`);
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("heading", { name: "tv-fix" })).toBeVisible();
  await expect(editors).toContainText("Mod, load order 1: adds 1, over the game 1, 1 shared, 1 differ.");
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
  await editors.getByRole("button", { name: "Open in Mods" }).click();
  await expect(page).toHaveURL(/\/mods\?path=.*tv-fix\.package$/);
});

test("resources show their names, and the filter finds them by name", async ({ page }) => {
  await page.goto(`/package?path=${encodeURIComponent(FIX)}#token=test`);
  const editors = page.getByRole("region", { name: "Editors" });
  const grid = editors.getByRole("grid", { name: "Resources" });
  await editors.getByRole("searchbox", { name: "Filter by name, type or key" }).fill("television");
  await expect(grid.getByRole("row")).toHaveCount(2);
  await grid.getByRole("row").nth(1).click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "Tuning - Television" })).toBeVisible();
  await expect(inspector).toContainText("BCON, resource 2 of the package");
});
