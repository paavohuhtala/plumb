import { expect, test } from "./fixtures";

test("a format spec opens from the index, and its links lead to other references", async ({
  page,
  visit,
  editors,
  location,
  docs,
}) => {
  await visit({ view: "docs" });
  await docs.section("Formats").getByRole("button", { name: "BHAV", exact: true }).click();
  await expect(page).toHaveURL(/\/docs\?page=formats%2Fbhav$/);
  await expect(docs.title).toHaveText("BHAV — SimAntics behaviour function");
  await expect(editors.tab("BHAV — SimAntics behaviour function")).toBeVisible();
  // Tables render as tables.
  await expect(docs.locator.getByRole("table").first()).toBeVisible();

  await location.crumb("Documentation").click();
  await expect(page).toHaveURL(/\/docs$/);
});

test("a heading's anchor scrolls to it, and an in-page link moves the anchor", async ({ page, visit, docs }) => {
  await visit({ view: "docs", page: "sima-reference", at: "lowering" });
  const lowering = docs.heading(/^Lowering/, 2);
  await expect(lowering).toBeInViewport();

  await visit({ view: "docs", page: "sima-reference" });
  await expect(lowering).not.toBeInViewport();
  await docs.locator.getByRole("link", { name: "Lowering", exact: true }).first().click();
  await expect(page).toHaveURL(/page=sima-reference&at=lowering$/);
  await expect(lowering).toBeInViewport();
});

test("the search finds headings across the references", async ({ page, visit, docs }) => {
  await visit({ view: "docs" });
  await docs.search.fill("lowering");
  await docs.results.getByRole("button", { name: "Lowering", exact: true }).click();
  await expect(page).toHaveURL(/page=sima-reference&at=lowering$/);
  await expect(docs.heading(/^Lowering/, 2)).toBeInViewport();
});

test("the Documentation sidebar lists the references", async ({ page, visit, sidebar }) => {
  await visit({ view: "home" });
  await sidebar.show("Documentation");
  await sidebar.section("Documentation", "Formats").getByRole("treeitem", { name: /^TTAB/ }).click();
  await expect(page).toHaveURL(/page=formats%2Fttab$/);
  await sidebar.section("Documentation", "Guides").getByRole("treeitem", { name: "Mod conflicts" }).click();
  await expect(page).toHaveURL(/page=mod-conflicts$/);
});
