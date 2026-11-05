import { expect, test } from "@playwright/test";
import { GERMAN_MENU, GERMAN_NAME, mockDaemon, object } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("game text starts in the game's language, and the status bar switches it", async ({ page }) => {
  await page.goto("/catalog?path=buy%2Felectronics#token=test");
  const grid = page.getByRole("grid", { name: "Objects" });
  // The game is in Finnish, which the television has no name in.
  await expect(grid.getByRole("gridcell", { name: object.name! })).toBeVisible();

  const picker = page.getByRole("button", { name: "Game language: Finnish" });
  await expect(picker).toHaveText("Suomi");
  await picker.click();
  const menu = page.getByRole("menu");
  // German has catalog names but no search index.
  await expect(menu.getByText("Search stays in English")).toBeVisible();
  await menu.getByRole("menuitemradio", { name: /^Deutsch/ }).click();
  // The English name shows under the German one.
  await expect(grid.getByRole("gridcell", { name: GERMAN_NAME })).toContainText(object.name!);

  // The choice is kept across a reload, and the palette switches back.
  await page.reload();
  await expect(page.getByRole("button", { name: "Game language: German" })).toBeVisible();
  await page.keyboard.press("Control+p");
  await page.getByRole("option", { name: "Game language: Suomi" }).click();
  await expect(page.getByRole("button", { name: "Game language: Finnish" })).toBeVisible();
  await expect(grid.getByText(GERMAN_NAME)).toHaveCount(0);
});

test("an object page shows its name and pie menu in the chosen language, with the English", async ({ page }) => {
  await page.addInitScript(() =>
    localStorage.setItem("plumbed-language", JSON.stringify({ state: { chosen: "de" }, version: 1 })),
  );
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}&part=interactions#token=test`);
  await expect(page.getByRole("tab", { name: GERMAN_NAME })).toBeVisible();
  const row = page.getByRole("grid", { name: "Interactions" }).getByRole("row", { name: new RegExp(GERMAN_MENU) });
  await row.getByText("50").click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: GERMAN_MENU })).toBeVisible();
  await expect(inspector.getByRole("definition").filter({ hasText: /^Watch$/ })).toBeVisible();
  await page.getByRole("button", { name: "Overview" }).click();
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("heading", { name: GERMAN_NAME })).toBeVisible();
  await expect(editors.getByText(object.name!, { exact: true })).toBeVisible();
});
