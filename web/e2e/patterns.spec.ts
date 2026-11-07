import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

const sidebar = (page: Page) => page.getByRole("complementary", { name: "Browser" });
const inspector = (page: Page) => page.getByRole("complementary", { name: "Inspector" });
const editors = (page: Page) => page.getByRole("region", { name: "Editors" });
const cells = (page: Page, name: string) => page.getByRole("grid", { name }).getByRole("gridcell");

test("Build mode lists floors and walls in the catalog tree, counted as the catalog offers them", async ({
  page,
  visit,
}) => {
  await visit({ view: "home" });
  const tree = sidebar(page).getByRole("tree", { name: "Catalog" });
  await tree.getByRole("treeitem", { name: /^Build mode/ }).press("ArrowRight");
  await expect(tree.getByRole("treeitem", { name: /^Floors/ })).toContainText("4");
  await expect(tree.getByRole("treeitem", { name: /^Walls/ })).toContainText("2");
  await tree.getByRole("treeitem", { name: /^Floors/ }).click();
  await expect(page).toHaveURL(/\/catalog\?path=build%2Ffloors/);
  await expect(page.getByRole("tab", { name: "Floors" })).toBeVisible();
  await expect(cells(page, "Floors")).toHaveCount(4);
  // The subsorts are its categories, as Buy mode's are; the arrow keys open them.
  await tree.getByRole("treeitem", { name: /^Floors/ }).press("ArrowRight");
  await expect(tree.getByRole("treeitem", { name: /^Carpet/ })).toContainText("2");
  await expect(tree.getByRole("treeitem", { name: /^Stone/ })).toContainText("1");
  await tree.getByRole("treeitem", { name: /^Carpet/ }).click();
  await expect(page).toHaveURL(/\/catalog\?path=build%2Ffloors%2Fcarpet/);
  await expect(page.getByRole("tab", { name: "Carpet" })).toBeVisible();
  await expect(cells(page, "Carpet")).toHaveCount(2);
});

test("the grid groups patterns under their subsort", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "build/floors" });
  const grid = page.getByRole("grid", { name: "Floors" });
  await expect(grid.getByRole("rowheader")).toHaveText(["Carpet2", "Stone1", "Wood1"]);
  const order = await cells(page, "Floors").allInnerTexts();
  expect(order.map((t) => t.split("\n")[0])).toEqual([
    "Fern Carpet",
    "Harvest Carpet",
    "Abstract Truth",
    "Cedar Planks",
  ]);
});

test("the game's thumbnail shows where a pack ships one, the texture elsewhere", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "build/floors" });
  const fern = cells(page, "Floors").filter({ hasText: "Fern Carpet" });
  await expect(fern.locator("img")).toHaveCount(1);
  await expect(fern.locator("span[data-kind]")).toHaveCount(0);
  await expect(cells(page, "Floors").filter({ hasText: "Harvest Carpet" }).locator("span[data-kind]")).toHaveCount(1);
});

test("a floor swatch repeats its texture at the floor's scale, a wall's is one segment", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "build/floors" });
  const swatch = (name: string) => cells(page, "Floors").filter({ hasText: name }).locator("span[data-kind]");
  // A swatch is a patch two tiles across: a texture repeating every tile covers half of it, every two tiles all of it.
  await expect(swatch("Harvest Carpet")).toHaveCSS("background-size", "50% 50%");
  await expect(swatch("Abstract Truth")).toHaveCSS("background-size", "100% 100%");
  await expect(swatch("Harvest Carpet")).toHaveCSS("background-image", /blob:/);
  await expect(swatch("Harvest Carpet")).toHaveCSS("background-repeat", "repeat");

  await visit({ view: "catalog", path: "build/walls" });
  const wall = page.getByRole("grid", { name: "Walls" }).getByRole("gridcell").filter({ hasText: "Olive Drab" });
  await expect(wall.locator("span[data-kind]")).toHaveCSS("background-image", /blob:/);
  expect(await wall.locator("span[data-kind]").evaluate((e) => [e.clientWidth, e.clientHeight])).toEqual([36, 72]);
});

test("the subsort, pack and text narrow the list, and the patterns the catalog hides show on request", async ({
  page,
  visit,
}) => {
  await visit({ view: "catalog", path: "build/floors" });
  const pane = editors(page);
  await expect(pane.getByText("4 floors")).toBeVisible();

  // The subsort is a category: it goes to its path and drops the group headings.
  await pane.getByRole("combobox", { name: "Subsort" }).selectOption({ label: "Carpet (2)" });
  await expect(page).toHaveURL(/path=build%2Ffloors%2Fcarpet/);
  await expect(cells(page, "Carpet")).toHaveCount(2);
  await expect(pane.getByText("2 of 4 floors")).toBeVisible();
  await expect(pane.getByRole("rowheader")).toHaveCount(0);
  await pane.getByRole("combobox", { name: "Subsort" }).selectOption("");
  await expect(page).toHaveURL(/path=build%2Ffloors$/);

  await pane.getByRole("combobox", { name: "Pack" }).selectOption("EP2");
  await expect(cells(page, "Floors")).toHaveCount(1);
  await expect(cells(page, "Floors").first()).toContainText("Fern Carpet");
  await pane.getByRole("combobox", { name: "Pack" }).selectOption("");

  await pane.getByRole("searchbox", { name: "Filter by name, material or GUID" }).fill("nothing matches this");
  await expect(cells(page, "Floors")).toHaveCount(0);
  await expect(pane.getByText("No floors match.")).toBeVisible();
  await pane.getByRole("searchbox", { name: "Filter by name, material or GUID" }).fill("0x0CC1B64A");
  await expect(cells(page, "Floors")).toHaveCount(1);
  await pane.getByRole("searchbox", { name: "Filter by name, material or GUID" }).fill("");

  await pane.getByRole("checkbox", { name: "Show 1 not in the catalog" }).check();
  await expect(cells(page, "Floors")).toHaveCount(5);
  await expect(cells(page, "Floors").filter({ hasText: "starburstRedBlack" })).toHaveCount(1);
  // Within the carpets, Fern Carpet (EP2) goes after the Base ones when sorted by pack.
  await expect(cells(page, "Floors").first()).toContainText("Fern Carpet");
  await pane.getByRole("combobox", { name: "Sort", exact: true }).selectOption({ label: "Sort by pack" });
  await expect(cells(page, "Floors").first()).toContainText("Harvest Carpet");
});

test("a click shows a pattern in the inspector with links to its resources, and Enter opens its definition", async ({
  page,
  visit,
}) => {
  await visit({ view: "catalog", path: "build/floors" });
  await cells(page, "Floors").filter({ hasText: "Abstract Truth" }).click();
  const side = inspector(page);
  await expect(side.getByRole("heading", { name: "Abstract Truth" })).toBeVisible();
  await expect(side).toContainText("Repeats every");
  await expect(side).toContainText("2 tiles");
  await expect(side).toContainText("Stone");
  await expect(side).toContainText("64 × 32");
  await expect(side.getByRole("button", { name: "floor_abstracttruth" })).toBeVisible();
  await expect(side.getByRole("button", { name: "floor-abstracttruth_txtr" })).toBeVisible();

  await cells(page, "Floors").filter({ hasText: "Cedar Planks" }).click();
  await expect(side.getByRole("heading", { name: "Cedar Planks" })).toBeVisible();
  await expect(side).toContainText("Color Enable Package");
  await expect(side).toContainText("CEP-EXTRA_Floors.package");

  await cells(page, "Floors").filter({ hasText: "Harvest Carpet" }).click();
  await expect(side).toContainText("0x0CC1B64A");
  await side.getByRole("button", { name: "floor-harvestcarpet_txtr" }).click();
  await expect(page).toHaveURL(/\/resource\?key=plumb%3ATXTR%2F1C0532FA%2FFF000000%2F14/);
});

test("Enter opens a pattern's definition", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "build/floors" });
  await cells(page, "Floors").filter({ hasText: "Harvest Carpet" }).dblclick();
  await expect(page).toHaveURL(/\/resource\?key=plumb%3ACCA8E925%2F4C8CC5C0%2F14/);
});

test("a pattern without a loaded texture says so", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "build/floors" });
  await editors(page).getByRole("checkbox", { name: "Show 1 not in the catalog" }).check();
  await cells(page, "Floors").filter({ hasText: "starburstRedBlack" }).click();
  const side = inspector(page);
  await expect(side.getByRole("heading", { name: "starburstRedBlack" })).toBeVisible();
  await expect(side).toContainText("Deprecated");
  await expect(side).toContainText("None, not loaded");
  await expect(side).toContainText("floor_starburstredblack, not loaded");
});

test("an XOBJ opens on a record: the pattern's swatch, links to its material and texture, and its properties", async ({
  page,
  visit,
}) => {
  await visit({ view: "resource", key: "plumb:CCA8E925/4C8CC5C0/14" });
  const contents = page.getByRole("region", { name: "Contents" });
  await expect(contents.getByRole("button", { name: "Record", pressed: true })).toBeVisible();
  const pattern = contents.getByRole("region", { name: "Pattern" });
  await expect(pattern.getByText("Harvest Carpet")).toBeVisible();
  await expect(pattern.locator("span[data-kind]")).toHaveCSS("background-size", "50% 50%");
  await expect(pattern.getByText("1 tile")).toBeVisible();
  await expect(pattern.getByRole("button", { name: "floor_harvestcarpet" })).toBeVisible();
  const properties = contents.getByRole("region", { name: "Properties" });
  await expect(properties.getByRole("row", { name: /subsort carpet/ })).toBeVisible();
  await expect(properties.getByRole("row", { name: /guid 214021706 uint32/ })).toBeVisible();

  await pattern.getByRole("button", { name: "floor-harvestcarpet_txtr" }).click();
  await expect(page).toHaveURL(/\/resource\?key=plumb%3ATXTR%2F1C0532FA%2FFF000000%2F14/);
});

test("opening a pattern from the grid lands on its record", async ({ page, visit }) => {
  await visit({ view: "catalog", path: "build/floors" });
  await cells(page, "Floors").filter({ hasText: "Harvest Carpet" }).dblclick();
  await expect(page).toHaveURL(/\/resource\?key=plumb%3ACCA8E925%2F4C8CC5C0%2F14/);
  await expect(page.getByRole("region", { name: "Contents" }).getByRole("region", { name: "Pattern" })).toBeVisible();
});
