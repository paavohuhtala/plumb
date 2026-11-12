import { expect, test } from "./fixtures";

test("the first tab sums up the install and leads to its parts", async ({ page, visit, home }) => {
  await visit({ view: "home" });
  await expect(home.heading).toBeVisible();
  await expect(home.locator).toContainText("1 package, 26 resources");
  await expect(home.packs.getByRole("row")).toHaveCount(3);
  await expect(home.card("Mods")).toContainText("2 installed, 2 in the game folder");
  await expect(home.card("Conflicts")).toContainText("1 conflict");
  await home.card("Conflicts").click();
  await expect(page).toHaveURL(/\/mods\?show=conflicts$/);
});
