import { expect, test } from "./fixtures";
import { GERMAN_MENU, GERMAN_NAME, object } from "./mock";

test("game text starts in the game's language, and the status bar switches it", async ({
  page,
  visit,
  titleBar,
  statusBar,
  catalog,
}) => {
  await visit({ view: "catalog", path: "buy/electronics" });
  // The game is in Finnish, which the television has no name in.
  await expect(catalog.objects.locator.getByRole("gridcell", { name: object.name! })).toBeVisible();

  await expect(statusBar.languagePicker("Suomi")).toHaveText("Suomi");
  const menu = await statusBar.openLanguageMenu("Suomi");
  // German has catalog names but no search index.
  await expect(menu.locator.getByText("Search stays in English")).toBeVisible();
  await menu.choose("Deutsch");
  // The English name shows under the German one.
  await expect(catalog.objects.locator.getByRole("gridcell", { name: GERMAN_NAME })).toContainText(object.name!);

  // The choice is kept across a reload, and the palette switches back.
  await page.reload();
  await expect(statusBar.languagePicker("Deutsch")).toBeVisible();
  const palette = await titleBar.ensureCommandPaletteOpen();
  await palette.option("Game language: Suomi").click();
  await expect(statusBar.languagePicker("Suomi")).toBeVisible();
  await expect(catalog.objects.locator.getByText(GERMAN_NAME)).toHaveCount(0);
});

test("an object page shows its name and pie menu in the chosen language, with the English", async ({
  page,
  visit,
  editors,
  inspector,
}) => {
  await page.addInitScript(() =>
    localStorage.setItem("plumbed-language", JSON.stringify({ state: { chosen: "de" }, version: 1 })),
  );
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await expect(editors.tab(GERMAN_NAME)).toBeVisible();
  const row = editors.locator
    .getByRole("grid", { name: "Interactions" })
    .getByRole("row", { name: new RegExp(GERMAN_MENU) });
  await row.getByText("50").click();
  await expect(inspector.heading(GERMAN_MENU)).toBeVisible();
  await expect(inspector.locator.getByRole("definition").filter({ hasText: /^Watch$/ })).toBeVisible();
  await editors.locator.getByRole("button", { name: "Overview" }).click();
  await expect(editors.heading(GERMAN_NAME)).toBeVisible();
  await expect(editors.locator.getByText(object.name!, { exact: true })).toBeVisible();
});
