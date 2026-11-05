import { expect, test, type Page } from "@playwright/test";
import { mockDaemon, object } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

const sidebar = (page: Page) => page.getByRole("complementary", { name: "Browser" });
const grid = (page: Page) => page.getByRole("grid", { name: "Objects" });
const rows = (page: Page) =>
  grid(page)
    .getByRole("row")
    .filter({ has: page.getByRole("gridcell") });

test("a category in the browser opens everything under it", async ({ page }) => {
  await page.goto("/#token=test");
  await sidebar(page)
    .getByRole("button", { name: /^Electronics/ })
    .click();
  await expect(page).toHaveURL(/\/catalog\?path=buy%2Felectronics/);
  await expect(page.getByRole("tab", { name: "Electronics" })).toBeVisible();
  await expect(rows(page)).toHaveCount(3);
  // The list spans two categories, so it has a Category column.
  await expect(grid(page).getByRole("columnheader", { name: "Category" })).toBeVisible();

  // Only the chevron expands.
  await expect(sidebar(page).getByRole("button", { name: /^Audio/ })).toBeHidden();
  await sidebar(page).getByRole("button", { name: "Expand Electronics" }).click();
  await expect(sidebar(page).getByRole("button", { name: /^Audio/ })).toBeVisible();
});

test("columns sort, and the filter narrows the list", async ({ page }) => {
  await page.goto("/catalog?path=buy#token=test");
  await expect(rows(page).first()).toContainText("SoMa Wall-Eye");
  await grid(page).getByRole("button", { name: "Price" }).click();
  await expect(rows(page).first()).toContainText("SoMa Wall-Eye");
  await expect(grid(page).getByRole("columnheader", { name: "Price" })).toHaveAttribute("aria-sort", "descending");
  await grid(page).getByRole("button", { name: "Price" }).click();
  await expect(rows(page).first()).toContainText("Zimmerform Stereo");

  await page.getByRole("searchbox", { name: "Filter by name, GUID or library" }).fill("television");
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByText("2 of 3 objects")).toBeVisible();
});

test("a click shows an object in the inspector, and a double click opens it", async ({ page }) => {
  await page.goto("/catalog?path=buy%2Felectronics%2Ftvs-and-computers#token=test");
  await rows(page).filter({ hasText: object.name! }).click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: object.name! })).toBeVisible();
  await expect(inspector).toContainText("0x3738A2E9");

  await page.keyboard.press("ArrowUp");
  await expect(inspector.getByRole("heading", { name: /SoMa Wall-Eye/ })).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/object%2F3738A2E9/);
  await expect(
    page.getByRole("region", { name: "Editors" }).getByRole("heading", { name: object.name! }),
  ).toBeVisible();
  // The catalog's pick goes with the list; the inspector shows the open object instead.
  await expect(inspector.getByText("Category")).toBeHidden();
  await expect(inspector.getByText("Object", { exact: true })).toBeVisible();
});

test("a breadcrumb widens the list and keeps the filter", async ({ page }) => {
  await page.goto("/catalog?path=buy%2Felectronics%2Ftvs-and-computers#token=test");
  await page.getByRole("searchbox", { name: "Filter by name, GUID or library" }).fill("o");
  await page.getByRole("navigation", { name: "Location" }).getByRole("button", { name: "Buy mode" }).click();
  await expect(page).toHaveURL(/\/catalog\?path=buy$/);
  await expect(page.getByRole("searchbox", { name: "Filter by name, GUID or library" })).toHaveValue("o");
  await expect(rows(page)).toHaveCount(3);
});
