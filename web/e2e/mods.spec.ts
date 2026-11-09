import { expect, test } from "./fixtures";
import { FIX, object } from "./mock";

test("mods list in load order, and a mod's page shows what it shares and which copy wins", async ({ page, visit }) => {
  await visit({ view: "mods" });
  const editors = page.getByRole("region", { name: "Editors" });
  const table = editors.getByRole("table", { name: "Mods" });
  await expect(table.getByRole("row")).toHaveCount(3);
  await expect(table.getByRole("row", { name: /tv-fix/ })).toContainText("1 shared, 1 differ");
  await editors.getByRole("button", { name: "Over the game" }).click();
  await expect(table.getByRole("row")).toHaveCount(2);
  await table.getByRole("button", { name: "tv-fix" }).click();
  await expect(page).toHaveURL(/\/package\?path=.*tv-fix\.package$/);
  const view = editors.getByRole("group", { name: "View" });
  await view.getByRole("button", { name: "Conflicts" }).click();

  await expect(editors.getByRole("region", { name: "Shares keys with" })).toContainText("tv-set1 key, wins 0");
  const shared = editors.getByRole("region", { name: "Shared with other mods" });
  await expect(shared).toContainText("loses to tv-set");
  await expect(shared).not.toContainText("tv-screen");
  await shared.getByRole("checkbox", { name: "Show 1 identical to the copy beneath" }).check();
  await expect(shared).toContainText("tv-screen");

  await page.getByRole("contentinfo").getByRole("button", { name: "1 conflict" }).click();
  await expect(page.getByRole("list", { name: "Problems" })).toContainText(
    "tv-fix and tv-set2 resources, Behaviour 1, Text 1",
  );
  await view.getByRole("button", { name: "Overview" }).click();
  await expect(editors.getByRole("region", { name: "Over the game" })).toContainText("in use");
  await expect(editors.getByRole("region", { name: "Adds" })).toContainText("Fix strings");

  await editors.getByRole("region", { name: "Over the game" }).getByRole("button", { name: "Compare" }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3ASTR%23.*&b=plumb%3ASTR%23.*c{32}$/);
  await expect(editors.getByRole("region", { name: "Differences" })).toContainText("Watch Movie Now");
});

test("conflicts group by the mods involved, and a group opens its resources", async ({ page, visit }) => {
  await visit({ view: "mods" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("button", { name: "Conflicts" }).click();
  await expect(page).toHaveURL(/\/mods\?show=conflicts$/);
  // Conflicts are the groups no patch explains; patches count apart, and one that does nothing is flagged.
  const headline = editors.locator("div", { hasText: /^1 conflict/ }).first();
  await expect(headline).toContainText("1 conflict2 patches, 1 has no effect3 harmless duplicates");
  await expect(editors).not.toContainText(/And \d+ more/);

  const head = editors.getByRole("button", { name: /^tv-fix and tv-set/ });
  await expect(head).toContainText("2 resourcesBehaviour 1Text 1");
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await head.click();
  const table = editors.getByRole("table", { name: "Conflicts of tv-fix and tv-set" });
  await expect(table.getByRole("row")).toHaveCount(3);
  await expect(table.getByRole("columnheader", { name: "Used" })).toHaveAttribute(
    "title",
    "The copy the game loads; it loads last.",
  );
  const tuning = table.getByRole("row", { name: /Tuning/ });
  await expect(tuning).toContainText("BCON");
  await expect(tuning).toContainText("Behaviour");
  await expect(tuning).toContainText("Replaces a game resource");
  await expect(tuning.getByRole("button", { name: "tv-set" })).toBeVisible();
  await expect(tuning.getByRole("button", { name: "tv-fix" })).toBeVisible();

  // A copy identical to the one in use isn't overridden in effect: tv-fix is said apart, and the mods whose copy loses
  // are listed, past the first few expanding in place.
  const names = table.getByRole("row", { name: /Channel names/ });
  await expect(names).toContainText("Same as used: tv-fix");
  await expect(names).toContainText("and 1 more");
  await expect(names.getByRole("button", { name: "d", exact: true })).toHaveCount(0);
  await names.getByRole("button", { name: "and 1 more" }).click();
  await expect(names.getByRole("button", { name: "d", exact: true })).toBeVisible();

  await tuning.getByRole("button", { name: "Compare" }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3ABCON.*b{32}&b=plumb%3ABCON.*d{32}$/);
  await expect(editors.getByRole("region", { name: "Differences" })).toContainText("values = [1, 2]");
});

test("a resource with several distinct contents among its overridden copies offers a menu to compare with", async ({
  page,
  visit,
}) => {
  await visit({ view: "mods", show: "conflicts" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("button", { name: /^tv-fix and tv-set/ }).click();
  const names = editors
    .getByRole("table", { name: "Conflicts of tv-fix and tv-set" })
    .getByRole("row", { name: /Channel names/ });
  // Each version is named by its mods, the nearest in load order first; tv-fix's copy is the one in use, not a version.
  await names.getByRole("button", { name: "Compare with…" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["a and 1 other", "c and 1 other"]);
  await page.getByRole("menuitem", { name: "c and 1 other" }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3ASTR%23.*%409{32}&b=plumb%3ASTR%23.*%40d{32}$/);
});

test("a patch reads as intended when it applies, and says why when it doesn't", async ({ page, visit }) => {
  await visit({ view: "mods", show: "conflicts" });
  const editors = page.getByRole("region", { name: "Editors" });
  // A group whose mods share a folder is named by it.
  const hair = editors.getByRole("button", { name: /^Hair, 6 mods/ });
  await expect(hair).toBeVisible();
  // A patch's resources aren't called conflicts.
  await hair.click();
  await expect(editors.getByRole("table", { name: "Resources of Hair, 6 mods" })).toBeVisible();
  await expect(editors.getByRole("table", { name: /^Conflicts of Hair/ })).toHaveCount(0);
  // A group is one set of mods, so who is used and overridden is said once, not on every row.
  const resources = editors.getByRole("table", { name: "Resources of Hair, 6 mods" });
  await expect(resources.getByRole("columnheader", { name: "Used" })).toHaveCount(0);
  const sets = hair.locator("xpath=following::dl[1]");
  await expect(sets).toContainText("Usedhair-patch");
  await expect(sets).toContainText("Same copy as usedhair-base");
  await expect(sets).toContainText("Overriddena, b, c and 1 more");
  await sets.getByRole("button", { name: "and 1 more" }).click();
  await expect(sets.getByRole("button", { name: "d", exact: true })).toBeVisible();
  // The first copy it overrides is the same as its own, so comparing goes to the first that differs.
  await resources.getByRole("button", { name: "Compare" }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3ATXTR.*%40b{32}&b=plumb%3ATXTR.*%40d{32}$/);
  await page.goBack();
  const works = editors.getByText("hair-patch patches hair-base", { exact: true });
  await expect(works).toBeVisible();
  await expect(works).toHaveAttribute("title", "adds nothing\nsame keys as the base");
  await expect(
    editors.getByText("lamp-fix patches lamp, but lamp loads after it, so it has no effect", { exact: true }),
  ).toBeVisible();
});

test("the status bar and Problems panel list the conflicts and the patches that do nothing", async ({
  page,
  visit,
}) => {
  // Anywhere but a Mods tab, the status bar leads to the Conflicts view.
  await visit({ view: "home" });
  const status = page.getByRole("contentinfo").getByRole("button", { name: "1 conflict, 1 patch has no effect" });
  await status.click();
  await expect(page).toHaveURL(/\/mods\?show=conflicts$/);

  // On one, it opens the Problems panel: each conflict group and each patch with no effect, but not a patch that works.
  await status.click();
  const problems = page.getByRole("list", { name: "Problems" });
  await expect(problems.getByRole("listitem")).toHaveCount(2);
  await expect(problems).toContainText("tv-fix and tv-set2 resources, Behaviour 1, Text 1");
  await expect(problems).not.toContainText("hair-patch");
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("table", { name: /^Resources of lamp-fix/ })).toHaveCount(0);

  // A row opens its group in the Conflicts view.
  await problems.getByRole("button", { name: /lamp-fix patches lamp/ }).click();
  await expect(page).toHaveURL(/\/mods\?show=conflicts&group=plumb%3AXOBJ/);
  await expect(editors.getByRole("table", { name: /^Resources of lamp-fix/ })).toBeVisible();
});

/** A duplicate: the same resource in both mods, with the same contents. */
const row = (n: number) => ({
  key: `plumb:TXTR/1C0532FA/${n}`,
  name: `tv-screen-${n}`,
  type_name: "TXTR",
  category: "other",
  identical: true,
  overrides_game: false,
  copies: [
    { package: "C:/Downloads/Fixes/tv-fix.package", hash: null, position: 1 },
    { package: "C:/Downloads/Set/tv-set.package", hash: null, position: 0 },
  ],
});

test("duplicates load a page at a time once their section is opened", async ({ page, visit }) => {
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("/api/conflicts/duplicates")) asked.push(new URL(r.url()).searchParams.get("offset")!);
  });
  await page.route("**/api/conflicts/duplicates?*", (route) => {
    const offset = Number(new URL(route.request().url()).searchParams.get("offset"));
    return route.fulfill({ json: { total: 3, items: offset === 0 ? [row(1), row(2)] : [row(3)] } });
  });
  await visit({ view: "mods", show: "conflicts" });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("button", { name: /^tv-fix and tv-set/ })).toBeVisible();
  expect(asked).toEqual([]);

  await editors.getByRole("button", { name: "Harmless duplicates (3)" }).click();
  const table = editors.getByRole("table", { name: "Harmless duplicates" });
  await expect(table.getByRole("row")).toHaveCount(3);
  await expect(editors).toContainText("2 of 3");
  await expect(table.getByRole("button", { name: "Compare" })).toHaveCount(0);
  await editors.getByRole("button", { name: "Load more" }).click();
  await expect(table.getByRole("row")).toHaveCount(4);
  await expect(editors.getByRole("button", { name: "Load more" })).toHaveCount(0);
  expect(asked).toEqual(["0", "2"]);
});

test("the conflicts view and a mod's shared resources lead to the guide", async ({ page, visit }) => {
  await visit({ view: "mods", show: "conflicts" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("button", { name: "About mod conflicts" }).click();
  await expect(page).toHaveURL(/\/docs\?page=mod-conflicts$/);
  await expect(editors.getByRole("heading", { name: "Mod conflicts", level: 1 })).toBeVisible();
  await expect(editors.getByRole("heading", { name: "Load order", level: 2 })).toBeVisible();

  await visit({ view: "package", path: FIX, tab: "conflicts" });
  await editors
    .getByRole("region", { name: "Shared with other mods" })
    .getByRole("button", { name: "About conflicts" })
    .click();
  await expect(page).toHaveURL(/\/docs\?page=mod-conflicts$/);
});

test("an object from a mod names its package, which opens the mod's page", async ({ page, visit }) => {
  await page.route("**/api/object?*", (route) =>
    route.fulfill({ json: { ...object, layer: "user", pack: "", package: FIX } }),
  );
  await visit({ view: "resource", key: object.uri });
  await page.getByRole("region", { name: "Identity" }).getByRole("button", { name: "tv-fix" }).click();
  await expect(page).toHaveURL(/\/package\?path=.*tv-fix\.package$/);
});

test("Sources lists the Downloads folders, and a folder opens the mods in it", async ({ page, visit }) => {
  await visit({ view: "home" });
  await page.getByRole("navigation", { name: "Sidebar views" }).getByRole("button", { name: "Sources" }).click();
  const mods = page.getByRole("group", { name: "Mods" });
  // A folder's subfolders open from the keyboard; its row opens the list.
  await mods.getByRole("treeitem", { name: /^Downloads/ }).focus();
  await page.keyboard.press("ArrowRight");
  await mods.getByRole("treeitem", { name: /^Fixes/ }).click();
  await expect(page).toHaveURL(/\/mods\?folder=Downloads%2FFixes$/);
  const table = page.getByRole("region", { name: "Editors" }).getByRole("table", { name: "Mods" });
  await expect(table.getByRole("row", { name: /tv-fix/ })).toBeVisible();
  await expect(table.getByRole("row", { name: /tv-set/ })).toHaveCount(0);
  await mods.getByRole("treeitem", { name: /^All mods/ }).click();
  await expect(page).toHaveURL(/\/mods$/);
});

test("Sources keeps the game's own data apart from the mods", async ({ page, visit }) => {
  await visit({ view: "home" });
  await page.getByRole("navigation", { name: "Sidebar views" }).getByRole("button", { name: "Sources" }).click();
  await expect(page.getByRole("group", { name: "Mods" }).getByRole("treeitem", { name: /PetBreeds/ })).toHaveCount(0);
  const data = page.getByRole("group", { name: "Game data" });
  await data.getByRole("treeitem", { name: /^Pet breeds/ }).click();
  await expect(data.getByRole("treeitem", { name: /1 unchanged/ })).toBeVisible();
  await data.getByRole("treeitem", { name: /Husky/ }).click();
  await expect(page).toHaveURL(/\/package\?path=.*Husky\.package$/);
  await expect(page.getByText("Game data, changed by the game.")).toBeVisible();
});

test("Sources lists the Maxis packs, and a pack's page lists its files", async ({ page, visit }) => {
  await visit({ view: "home" });
  await page.getByRole("navigation", { name: "Sidebar views" }).getByRole("button", { name: "Sources" }).click();
  await page
    .getByRole("group", { name: "Maxis" })
    .getByRole("treeitem", { name: /^Mansion & Garden Stuff/ })
    .click();
  await expect(page).toHaveURL(/\/pack\?code=SP9$/);
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("heading", { name: "Mansion & Garden Stuff" })).toBeVisible();
  await editors.getByRole("group", { name: "View" }).getByRole("button", { name: "Files" }).click();
  await expect(page).toHaveURL(/\/pack\?code=SP9&tab=files$/);
  await editors.getByRole("button", { name: "Res/Objects/objects.package" }).click();
  await expect(page).toHaveURL(/\/package\?path=/);
  await editors.getByRole("button", { name: "Mansion & Garden Stuff" }).click();
  await expect(page).toHaveURL(/\/pack\?code=SP9$/);

  // Files shows every package by folder instead.
  const sidebar = page.getByRole("complementary", { name: "Sources" });
  await sidebar.getByRole("group", { name: "Show" }).getByRole("button", { name: "Files" }).click();
  await expect(sidebar.getByRole("tree", { name: "Packages" })).toBeVisible();
  await expect(sidebar.getByRole("group", { name: "Maxis" })).toHaveCount(0);
});
