import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { object, tree } from "./mock";

const tabs = (page: Page) => page.getByRole("region", { name: "Editors" }).getByRole("tab");

test("a link replaces the preview tab, and Back returns to what it showed", async ({ page, visit }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await expect(page.getByRole("tab", { name: object.name! })).toBeVisible();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(tabs(page)).toHaveCount(1);
  await expect(page.getByRole("tab", { name: tree.name! })).toBeVisible();
  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await expect(page.getByRole("grid", { name: "Interactions" })).toBeVisible();
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("a kept tab stays when the next link opens", async ({ page, visit }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await page.getByRole("tab", { name: object.name! }).dblclick();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(tabs(page)).toHaveCount(2);
  await page.getByRole("tab", { name: object.name! }).click();
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("the title bar toggles the regions and the theme", async ({ page, visit }) => {
  await visit({ view: "resource", key: object.uri });
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector).toBeVisible();
  await page.getByRole("button", { name: "Toggle inspector" }).click();
  await expect(inspector).toBeHidden();
  await page.getByRole("button", { name: "Toggle inspector" }).click();
  await expect(inspector).toBeVisible();

  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  await page.emulateMedia({ colorScheme: "light" });
  await page.getByRole("button", { name: "Switch light and dark" }).click();
  expect(await theme()).toBe("dark");
  await page.getByRole("button", { name: "Switch light and dark" }).click();
  expect(await theme()).toBe("light");
});

test("the status bar shows the connection and the index", async ({ page, visit }) => {
  await visit({ view: "resource", key: object.uri });
  const status = page.getByRole("contentinfo");
  await expect(status).toContainText("Connected");
  await expect(status).toContainText("1 package, 26 resources");
});

test("a middle click closes a tab", async ({ page, visit }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await tabs(page).first().dblclick();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(tabs(page)).toHaveCount(2);
  await tabs(page).filter({ hasText: tree.name! }).click({ button: "middle" });
  await expect(tabs(page)).toHaveCount(1);
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("the bottom panel's tabs move with the arrow keys and name their panels", async ({ page, visit }) => {
  await visit({ view: "home" });
  const panel = page.getByRole("region", { name: "Bottom panel" });
  const output = panel.getByRole("tab", { name: "Output" });
  await expect(output).toHaveAttribute("aria-selected", "true");
  await expect(panel.getByRole("tabpanel", { name: "Output" })).toHaveAttribute(
    "id",
    (await output.getAttribute("aria-controls"))!,
  );
  await output.focus();
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Enter");
  await expect(panel.getByRole("tab", { name: "References" })).toHaveAttribute("aria-selected", "true");
  await expect(panel.getByRole("tabpanel", { name: "References" })).toContainText("Press X on a name");
});

test("the package filter opens the folders with matches and keeps the focus while typing", async ({ page, visit }) => {
  await visit({ view: "home" });
  await page.getByRole("navigation", { name: "Sidebar views" }).getByRole("button", { name: "Sources" }).click();
  await page.getByRole("group", { name: "Show" }).getByRole("button", { name: "Files" }).click();
  const packages = page.getByRole("group", { name: "Packages" });
  const list = packages.getByRole("tree", { name: "Packages" });
  await expect(list.getByRole("treeitem", { name: /^objects\.package/ })).toBeHidden();

  const filter = packages.getByRole("searchbox", { name: "Filter packages" });
  await filter.click();
  await page.keyboard.type("objects");
  // Every folder above a match is open, and typing never left the field.
  await expect(list.getByRole("treeitem", { name: /^objects\.package/ })).toBeVisible();
  await expect(filter).toBeFocused();
  await page.keyboard.type(".pack");
  await expect(filter).toBeFocused();
  await expect(list.getByRole("treeitem", { name: /^objects\.package/ })).toBeVisible();
});
