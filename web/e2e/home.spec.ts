import { expect, test } from "@playwright/test";
import { mockDaemon } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("the first tab sums up the install and leads to its parts", async ({ page }) => {
  await page.goto("/#token=test");
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("heading", { name: "Your game" })).toBeVisible();
  await expect(editors).toContainText("1 package, 26 resources");
  await expect(editors.getByRole("region", { name: "Packs" }).getByRole("row")).toHaveCount(3);
  const start = editors.getByRole("region", { name: "Start here" });
  await expect(start.getByRole("button", { name: /^Mods/ })).toContainText("2 installed");
  await expect(start.getByRole("button", { name: /^Conflicts/ })).toContainText("1 key differs between mods");
  await start.getByRole("button", { name: /^Conflicts/ }).click();
  await expect(page).toHaveURL(/\/mods\?show=conflicts$/);
});
