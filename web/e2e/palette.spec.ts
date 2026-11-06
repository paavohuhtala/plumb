import { expect, test, type Page } from "@playwright/test";
import { mockDaemon, object, tree } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

const tabs = (page: Page) => page.getByRole("region", { name: "Editors" }).getByRole("tab");
const palette = (page: Page) => page.getByRole("dialog", { name: "Go to anything" });

test("Ctrl+P finds a tree by name and opens it", async ({ page }) => {
  await page.goto("/#token=test");
  await page.keyboard.press("Control+p");
  await expect(palette(page)).toBeVisible();
  await page.keyboard.type("watch");
  const results = palette(page).getByRole("option");
  await expect(results.filter({ hasText: "Interaction - Watch" })).toBeVisible();
  await expect(results.filter({ hasText: "Watch Movie" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(palette(page)).toBeHidden();
  await expect(page.getByRole("tab", { name: tree.name! })).toBeVisible();
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
});

test("a Lua function found by name opens on the Lua API page", async ({ page }) => {
  await page.goto("/#token=test");
  await page.keyboard.press("Control+p");
  await page.keyboard.type("gettemp");
  const hit = palette(page).getByRole("option", { name: /GetTemp\(p1: integer\) -> number/ });
  await expect(hit).toBeVisible();
  await hit.click();
  await expect(page).toHaveURL(/\/lua\?at=plumb%3Alua%2FGetTemp$/);
  await expect(
    page.getByRole("complementary", { name: "Inspector" }).getByRole("heading", { name: "GetTemp" }),
  ).toBeVisible();
});

test("a scope narrows the results", async ({ page }) => {
  await page.goto("/#token=test");
  await page.getByRole("button", { name: /Go to object, tree, string or GUID/ }).click();
  await page.keyboard.type("t");
  await palette(page).getByRole("button", { name: "Objects" }).click();
  const results = palette(page).getByRole("option");
  await expect(results).toHaveCount(1);
  await expect(results).toContainText(object.name!);
});

test("Ctrl+Enter opens the result beside the focused editor", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}#token=test`);
  await expect(tabs(page)).toHaveCount(1);
  await page.keyboard.press("Control+p");
  await page.keyboard.type("Interaction");
  await expect(palette(page).getByRole("option").first()).toContainText("Interaction - Watch");
  await page.keyboard.press("Control+Enter");
  await expect(tabs(page)).toHaveCount(2);
  await expect(page.getByRole("region", { name: "Editors" }).getByRole("tablist")).toHaveCount(2);
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
});

test("commands run from the palette, and Escape closes it", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}#token=test`);
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector).toBeVisible();
  await page.keyboard.press("Control+p");
  await page.keyboard.type("inspector");
  await page.keyboard.press("Enter");
  await expect(inspector).toBeHidden();

  await page.keyboard.press("Control+p");
  await expect(palette(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(palette(page)).toBeHidden();
});
