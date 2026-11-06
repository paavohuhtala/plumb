import { expect, test, type Page } from "@playwright/test";
import { mockDaemon, object, tree } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

const tabs = (page: Page) => page.getByRole("region", { name: "Editors" }).getByRole("tab");
const open = (key: string) => `/resource?key=${encodeURIComponent(key)}#token=test`;
const interactions = (key: string) => `/resource?key=${encodeURIComponent(key)}&part=interactions#token=test`;

test("a link replaces the preview tab, and Back returns to what it showed", async ({ page }) => {
  await page.goto(interactions(object.uri));
  await expect(page.getByRole("tab", { name: object.name! })).toBeVisible();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(tabs(page)).toHaveCount(1);
  await expect(page.getByRole("tab", { name: tree.name! })).toBeVisible();
  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await expect(page.getByRole("grid", { name: "Interactions" })).toBeVisible();
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("a kept tab stays when the next link opens", async ({ page }) => {
  await page.goto(interactions(object.uri));
  await page.getByRole("tab", { name: object.name! }).dblclick();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(tabs(page)).toHaveCount(2);
  await page.getByRole("tab", { name: object.name! }).click();
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("the title bar toggles the regions and the theme", async ({ page }) => {
  await page.goto(open(object.uri));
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

test("the status bar shows the connection and the index", async ({ page }) => {
  await page.goto(open(object.uri));
  const status = page.getByRole("contentinfo");
  await expect(status).toContainText("Connected");
  await expect(status).toContainText("1 package, 26 resources");
});

test("a middle click closes a tab", async ({ page }) => {
  await page.goto(interactions(object.uri));
  await tabs(page).first().dblclick();
  await page.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(tabs(page)).toHaveCount(2);
  await tabs(page).filter({ hasText: tree.name! }).click({ button: "middle" });
  await expect(tabs(page)).toHaveCount(1);
  await expect(page).toHaveURL(/object%2F3738A2E9/);
});

test("the bottom panel's tabs move with the arrow keys and name their panels", async ({ page }) => {
  await page.goto("/#token=test");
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
