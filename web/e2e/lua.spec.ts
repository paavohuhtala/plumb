import { expect, test } from "./fixtures";

test("the Lua API lists functions by owner, and a function shows in the inspector", async ({
  page,
  visit,
  sidebar,
  inspector,
  lua,
}) => {
  await visit({ view: "home" });
  await sidebar.show("Documentation");
  const browser = sidebar.section("Documentation", "Lua API");
  await browser.getByRole("treeitem", { name: /^Classes/ }).click();
  await browser.getByRole("treeitem", { name: /^Inventory/ }).click();
  await expect(page).toHaveURL(/\/lua\?at=Inventory$/);

  const inventory = lua.owner("Inventory");
  await expect(inventory).toContainText("Inventory.new()");
  await expect(inventory).toContainText("Inventory:getCount(...) -> any");
  await expect(inventory).toContainText("kMaxTokens");

  const globals = lua.owner("Globals");
  await globals.getByRole("button", { name: /SetTemp\(p1: integer, p2: number\)/ }).click();
  await expect(inspector.heading("SetTemp")).toBeVisible();
  await expect(inspector.locator).toContainText("frame write: writes the running stack frame");
  await expect(inspector.locator).toContainText("temp index out of range");

  await lua.filter.fill("snow");
  await expect(lua.owner("nWorld")).toContainText("nWorld.GetSnowLevel(...) -> any");
  await expect(globals).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(lua.filter).toHaveValue("");
  await expect(globals).toBeVisible();
});

test("a function's id opens the API at it, picked", async ({ visit, editors, inspector }) => {
  await visit({ view: "lua", at: "plumb:lua/GetTemp" });
  await expect(inspector.heading("GetTemp")).toBeVisible();
  await expect(inspector.locator).toContainText("vm");
  await expect(editors.tab("Lua API")).toBeVisible();
});

test("the documentation opens from the home page, and the Lua API leads back to it", async ({
  page,
  visit,
  editors,
  location,
  home,
}) => {
  await visit({ view: "home" });
  await home.locator
    .getByRole("region", { name: "Documentation" })
    .getByRole("button", { name: /^Lua API/ })
    .click();
  await expect(page).toHaveURL(/\/lua$/);
  await location.crumb("Documentation").click();
  await expect(page).toHaveURL(/\/docs$/);
  await expect(editors.heading("Documentation")).toBeVisible();
  await expect(editors.locator.getByRole("button", { name: /^Lua API/ })).toBeVisible();
});
