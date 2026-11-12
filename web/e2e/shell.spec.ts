import { expect, test } from "./fixtures";
import { object, tree } from "./mock";

test("a link replaces the preview tab, and Back returns to what it showed", async ({
  page,
  visit,
  titleBar,
  editors,
}) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await expect(editors.tab(object.name!)).toBeVisible();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(editors.tabs).toHaveCount(1);
  await expect(editors.tab(tree.name!)).toBeVisible();
  await titleBar.back.click();
  await expect(editors.locator.getByRole("grid", { name: "Interactions" })).toBeVisible();
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("a kept tab stays when the next link opens", async ({ page, visit, editors }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await editors.tab(object.name!).dblclick();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(editors.tabs).toHaveCount(2);
  await editors.tab(object.name!).click();
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("the title bar toggles the regions and the theme", async ({ page, visit, titleBar, inspector }) => {
  await visit({ view: "resource", key: object.uri });
  await expect(inspector.locator).toBeVisible();
  await titleBar.toggle("inspector").click();
  await expect(inspector.locator).toBeHidden();
  await titleBar.toggle("inspector").click();
  await expect(inspector.locator).toBeVisible();

  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  await page.emulateMedia({ colorScheme: "light" });
  await titleBar.theme.click();
  expect(await theme()).toBe("dark");
  await titleBar.theme.click();
  expect(await theme()).toBe("light");
});

test("the status bar shows the connection and the index", async ({ visit, statusBar }) => {
  await visit({ view: "resource", key: object.uri });
  await expect(statusBar.locator).toContainText("Connected");
  await expect(statusBar.locator).toContainText("1 package, 26 resources");
});

test("a middle click closes a tab", async ({ page, visit, editors }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await editors.tabs.first().dblclick();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(editors.tabs).toHaveCount(2);
  await editors.tabs.filter({ hasText: tree.name! }).click({ button: "middle" });
  await expect(editors.tabs).toHaveCount(1);
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("the bottom panel's tabs move with the arrow keys and name their panels", async ({ page, visit, bottomPanel }) => {
  await visit({ view: "home" });
  const output = bottomPanel.tab("Output");
  await expect(output).toHaveAttribute("aria-selected", "true");
  await expect(bottomPanel.tabPanel("Output")).toHaveAttribute("id", (await output.getAttribute("aria-controls"))!);
  await output.focus();
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Enter");
  await expect(bottomPanel.tab("References")).toHaveAttribute("aria-selected", "true");
  await expect(bottomPanel.tabPanel("References")).toContainText("Press X on a name");
});

test("the package filter opens the folders with matches and keeps the focus while typing", async ({
  page,
  visit,
  sidebar,
}) => {
  await visit({ view: "home" });
  const panel = await sidebar.show("Sources");
  await panel.getByRole("group", { name: "Show" }).getByRole("button", { name: "Files" }).click();
  const packages = sidebar.section("Sources", "Packages");
  const list = sidebar.tree("Sources", "Packages");
  await expect(list.item(/^objects\.package/)).toBeHidden();

  const filter = packages.getByRole("searchbox", { name: "Filter packages" });
  await filter.click();
  await page.keyboard.type("objects");
  // Every folder above a match is open, and typing never left the field.
  await expect(list.item(/^objects\.package/)).toBeVisible();
  await expect(filter).toBeFocused();
  await page.keyboard.type(".pack");
  await expect(filter).toBeFocused();
  await expect(list.item(/^objects\.package/)).toBeVisible();
});
