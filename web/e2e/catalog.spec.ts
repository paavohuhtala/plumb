import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { object } from "./mock";

const sidebar = (page: Page) => page.getByRole("complementary", { name: "Browser" });
const grid = (page: Page) => page.getByRole("grid", { name: "Objects" });
const rows = (page: Page) =>
  grid(page)
    .getByRole("row")
    .filter({ has: page.getByRole("gridcell") });

/** Waits until an image has decoded, not only been inserted. */
const loaded = (img: ReturnType<Page["locator"]>) =>
  expect.poll(() => img.evaluate((e) => (e as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);

test("a category in the browser opens everything under it", async ({ page, visit }) => {
  await visit({ view: "home" });
  await sidebar(page)
    .getByRole("treeitem", { name: /^Electronics/ })
    .click();
  await expect(page).toHaveURL(/\/catalog\?path=buy%2Felectronics/);
  await expect(page.getByRole("tab", { name: "Electronics" })).toBeVisible();
  await expect(rows(page)).toHaveCount(3);
  // The list spans two categories, so it has a Category column.
  await expect(grid(page).getByRole("columnheader", { name: "Category" })).toBeVisible();

  // Opening the list doesn't expand the category; the arrow keys do, and walk the tree.
  const tree = sidebar(page).getByRole("tree", { name: "Catalog" });
  const electronics = tree.getByRole("treeitem", { name: /^Electronics/ });
  const audio = tree.getByRole("treeitem", { name: /^Audio/ });
  await expect(audio).toBeHidden();
  await expect(electronics).toHaveAttribute("aria-expanded", "false");
  await electronics.press("ArrowRight");
  await expect(audio).toBeVisible();
  await electronics.press("ArrowRight");
  const tvs = tree.getByRole("treeitem", { name: /^TVs and computers/ });
  await expect(tvs).toBeFocused();
  await tvs.press("ArrowDown");
  await expect(audio).toBeFocused();
  await audio.press("ArrowLeft");
  await expect(electronics).toBeFocused();
  await electronics.press("ArrowLeft");
  await expect(audio).toBeHidden();
  await expect(electronics).toHaveAttribute("aria-expanded", "false");
  await electronics.press("ArrowDown");
  await expect(tree.getByRole("treeitem").nth(2)).toBeFocused();
  await electronics.press("Home");
  await expect(tree.getByRole("treeitem").first()).toBeFocused();
});

test("rows show the game's thumbnail where it has one, asking once for each object", async ({ page, visit }) => {
  const asked = new Map<string, number>();
  page.on("request", (r) => {
    const key = r.url().includes("/api/thumbnail") ? new URL(r.url()).searchParams.get("key") : null;
    if (key) asked.set(key, (asked.get(key) ?? 0) + 1);
  });
  await visit({ view: "catalog", path: "buy/electronics" });
  await expect(rows(page)).toHaveCount(3);
  await expect(rows(page).filter({ hasText: object.name! }).locator("img")).toHaveCount(1);
  await expect(grid(page).locator("img")).toHaveCount(1);
  await expect.poll(() => asked.size).toBe(3);
  expect([...asked.values()].every((n) => n === 1)).toBe(true);

  await loaded(grid(page).locator("img"));

  // Rows filtered away and back mount again, and an object without a thumbnail isn't asked about twice.
  const filter = page.getByRole("searchbox", { name: "Filter by name, GUID or library" });
  await filter.fill("nothing matches this");
  await expect(rows(page)).toHaveCount(0);
  await filter.fill("");
  await expect(rows(page)).toHaveCount(3);
  await expect(grid(page).locator("img")).toHaveCount(1);
  expect([...asked.values()].every((n) => n === 1)).toBe(true);

  await rows(page).filter({ hasText: object.name! }).dblclick();
  const hero = page.getByRole("region", { name: "Editors" }).locator("header img");
  await expect(hero).toHaveCount(1);
  await loaded(hero);
});

test("a list narrows to one pack, and shows as a grid of pictures the arrow keys move through", async ({
  page,
  visit,
}) => {
  await visit({ view: "catalog", path: "buy/electronics" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("combobox", { name: "Pack" }).selectOption("EP2");
  await expect(rows(page)).toHaveCount(1);
  await editors.getByRole("combobox", { name: "Pack" }).selectOption("");
  await expect(rows(page)).toHaveCount(3);

  await editors.getByRole("button", { name: "Grid" }).click();
  const cells = grid(page).getByRole("gridcell");
  await expect(cells).toHaveCount(3);
  await cells.filter({ hasText: object.name! }).click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: object.name! })).toBeVisible();
  // The picked object's picture heads the inspector.
  await loaded(inspector.locator("img"));
  await page.keyboard.press("ArrowRight");
  await expect(grid(page).getByRole("gridcell", { selected: true })).toContainText("Zimmerform");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/resource\?key=plumb%3Aobject/);
});

test("columns sort, and the filter narrows the list", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "buy" });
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

test("a click shows an object in the inspector, and a double click opens it", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "buy/electronics/tvs-and-computers" });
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

test("a breadcrumb widens the list and keeps the filter", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "buy/electronics/tvs-and-computers" });
  await page.getByRole("searchbox", { name: "Filter by name, GUID or library" }).fill("o");
  await page.getByRole("navigation", { name: "Location" }).getByRole("button", { name: "Buy mode" }).click();
  await expect(page).toHaveURL(/\/catalog\?path=buy$/);
  await expect(page.getByRole("searchbox", { name: "Filter by name, GUID or library" })).toHaveValue("o");
  await expect(rows(page)).toHaveCount(3);
});
