import { expect, test } from "./fixtures";
import { object } from "./mock";
import { expectImageLoaded } from "./pom/images";

test("a category in the browser opens everything under it", async ({ page, visit, sidebar, editors, catalog }) => {
  await visit({ view: "home" });
  const tree = sidebar.tree("Browser", "Catalog");
  const electronics = tree.getByRole("treeitem", { name: /^Electronics/ });
  await electronics.click();
  await expect(page).toHaveURL(/\/catalog\?path=buy%2Felectronics/);
  await expect(editors.tab("Electronics")).toBeVisible();
  await expect(catalog.rows).toHaveCount(3);
  // The list spans two categories, so it has a Category column.
  await expect(catalog.columnHeader("Category")).toBeVisible();

  // Opening the list doesn't expand the category; the arrow keys do, and walk the tree.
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

test("rows show the game's thumbnail where it has one, asking once for each object", async ({
  page,
  visit,
  editors,
  catalog,
}) => {
  const asked = new Map<string, number>();
  page.on("request", (r) => {
    const key = r.url().includes("/api/thumbnail") ? new URL(r.url()).searchParams.get("key") : null;
    if (key) asked.set(key, (asked.get(key) ?? 0) + 1);
  });
  await visit({ view: "catalog", path: "buy/electronics" });
  await expect(catalog.rows).toHaveCount(3);
  await expect(catalog.row(object.name!).locator("img")).toHaveCount(1);
  await expect(catalog.grid.locator("img")).toHaveCount(1);
  await expect.poll(() => asked.size).toBe(3);
  expect([...asked.values()].every((n) => n === 1)).toBe(true);

  await expectImageLoaded(catalog.grid.locator("img"));

  // Rows filtered away and back mount again, and an object without a thumbnail isn't asked about twice.
  await catalog.filter.fill("nothing matches this");
  await expect(catalog.rows).toHaveCount(0);
  await catalog.filter.fill("");
  await expect(catalog.rows).toHaveCount(3);
  await expect(catalog.grid.locator("img")).toHaveCount(1);
  expect([...asked.values()].every((n) => n === 1)).toBe(true);

  await catalog.row(object.name!).dblclick();
  const hero = editors.locator.locator("header img");
  await expect(hero).toHaveCount(1);
  await expectImageLoaded(hero);
});

test("a list narrows to one pack, and shows as a grid of pictures the arrow keys move through", async ({
  page,
  visit,
  inspector,
  catalog,
}) => {
  await visit({ view: "catalog", path: "buy/electronics" });
  await catalog.pack.selectOption("EP2");
  await expect(catalog.rows).toHaveCount(1);
  await catalog.pack.selectOption("");
  await expect(catalog.rows).toHaveCount(3);

  await catalog.layout("Grid");
  await expect(catalog.cells).toHaveCount(3);
  await catalog.cells.filter({ hasText: object.name! }).click();
  await expect(inspector.heading(object.name!)).toBeVisible();
  // The picked object's picture heads the inspector.
  await expectImageLoaded(inspector.locator.locator("img"));
  await page.keyboard.press("ArrowRight");
  await expect(catalog.grid.getByRole("gridcell", { selected: true })).toContainText("Zimmerform");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/resource\?key=plumb%3Aobject/);
});

test("columns sort, and the filter narrows the list", async ({ page, visit, catalog }) => {
  await visit({ view: "catalog", path: "buy" });
  await expect(catalog.rows.first()).toContainText("SoMa Wall-Eye");
  await catalog.sortBy("Price");
  await expect(catalog.rows.first()).toContainText("SoMa Wall-Eye");
  await expect(catalog.columnHeader("Price")).toHaveAttribute("aria-sort", "descending");
  await catalog.sortBy("Price");
  await expect(catalog.rows.first()).toContainText("Zimmerform Stereo");

  await catalog.filter.fill("television");
  await expect(catalog.rows).toHaveCount(2);
  await expect(page.getByText("2 of 3 objects")).toBeVisible();
});

test("a click shows an object in the inspector, and a double click opens it", async ({
  page,
  visit,
  editors,
  inspector,
  catalog,
}) => {
  await visit({ view: "catalog", path: "buy/electronics/tvs-and-computers" });
  await catalog.pick(object.name!);
  await expect(inspector.locator).toContainText("0x3738A2E9");

  await page.keyboard.press("ArrowUp");
  await expect(inspector.heading(/SoMa Wall-Eye/)).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/object%2F3738A2E9/);
  await expect(editors.heading(object.name!)).toBeVisible();
  // The catalog's pick goes with the list; the inspector shows the open object instead.
  await expect(inspector.locator.getByText("Category")).toBeHidden();
  await expect(inspector.locator.getByText("Object", { exact: true })).toBeVisible();
});

test("a breadcrumb widens the list and keeps the filter", async ({ page, visit, location, catalog }) => {
  await visit({ view: "catalog", path: "buy/electronics/tvs-and-computers" });
  await catalog.filter.fill("o");
  await location.crumb("Buy mode").click();
  await expect(page).toHaveURL(/\/catalog\?path=buy$/);
  await expect(catalog.filter).toHaveValue("o");
  await expect(catalog.rows).toHaveCount(3);
});
