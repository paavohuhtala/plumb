import { expect, test } from "./fixtures";
import { object, tree } from "./mock";

test("Ctrl+P finds a tree by name and opens it", async ({ page, visit, titleBar, editors }) => {
  await visit({ view: "home" });
  const palette = await titleBar.ensureCommandPaletteOpen();
  await expect(palette.locator).toBeVisible();
  await palette.search("watch");
  await expect(palette.result("Interaction - Watch")).toBeVisible();
  await expect(palette.result("Watch Movie")).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(palette.locator).toBeHidden();
  await expect(editors.tab(tree.name!)).toBeVisible();
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
});

test("a Lua function found by name opens on the Lua API page", async ({ page, visit, titleBar, inspector }) => {
  await visit({ view: "home" });
  const palette = await titleBar.ensureCommandPaletteOpen();
  await palette.search("gettemp");
  const hit = palette.option(/GetTemp\(p1: integer\) -> number/);
  await expect(hit).toBeVisible();
  await hit.click();
  await expect(page).toHaveURL(/\/lua\?at=plumb%3Alua%2FGetTemp$/);
  await expect(inspector.heading("GetTemp")).toBeVisible();
});

test("a scope narrows the results", async ({ visit, titleBar }) => {
  await visit({ view: "home" });
  const palette = await titleBar.openCommandPalette();
  await palette.search("t");
  await palette.scope("Objects");
  await expect(palette.options).toHaveCount(1);
  await expect(palette.options).toContainText(object.name!);
});

test("Ctrl+Enter opens the result beside the focused editor", async ({ page, visit, titleBar, editors }) => {
  await visit({ view: "resource", key: object.uri });
  await expect(editors.tabs).toHaveCount(1);
  const palette = await titleBar.ensureCommandPaletteOpen();
  await palette.search("Interaction");
  await expect(palette.options.first()).toContainText("Interaction - Watch");
  await page.keyboard.press("Control+Enter");
  await expect(editors.tabs).toHaveCount(2);
  await expect(editors.tabLists).toHaveCount(2);
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
});

test("commands run from the palette, and Escape closes it", async ({ page, visit, titleBar, inspector }) => {
  await visit({ view: "resource", key: object.uri });
  await expect(inspector.locator).toBeVisible();
  const palette = await titleBar.ensureCommandPaletteOpen();
  await palette.search("inspector");
  await page.keyboard.press("Enter");
  await expect(inspector.locator).toBeHidden();

  await titleBar.ensureCommandPaletteOpen();
  await expect(palette.locator).toBeVisible();
  await palette.close();
  await expect(palette.locator).toBeHidden();
});
