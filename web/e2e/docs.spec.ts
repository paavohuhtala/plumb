import { expect, test } from "./fixtures";

test("a format spec opens from the index, and its links lead to other references", async ({ page, visit }) => {
  await visit({ view: "docs" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("region", { name: "Formats" }).getByRole("button", { name: "BHAV", exact: true }).click();
  await expect(page).toHaveURL(/\/docs\?page=formats%2Fbhav$/);
  await expect(editors.getByRole("heading", { level: 1 })).toHaveText("BHAV — SimAntics behaviour function");
  await expect(page.getByRole("tab", { name: "BHAV — SimAntics behaviour function" })).toBeVisible();
  // Tables render as tables.
  await expect(editors.getByRole("table").first()).toBeVisible();

  await editors.getByRole("navigation", { name: "Location" }).getByRole("button", { name: "Documentation" }).click();
  await expect(page).toHaveURL(/\/docs$/);
});

test("a heading's anchor scrolls to it, and an in-page link moves the anchor", async ({ page, visit }) => {
  await visit({ view: "docs", page: "sima-reference", at: "lowering" });
  const editors = page.getByRole("region", { name: "Editors" });
  const lowering = editors.getByRole("heading", { name: /^Lowering/, level: 2 });
  await expect(lowering).toBeInViewport();

  await visit({ view: "docs", page: "sima-reference" });
  await expect(lowering).not.toBeInViewport();
  await editors.getByRole("link", { name: "Lowering", exact: true }).first().click();
  await expect(page).toHaveURL(/page=sima-reference&at=lowering$/);
  await expect(lowering).toBeInViewport();
});

test("the search finds headings across the references", async ({ page, visit }) => {
  await visit({ view: "docs" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("searchbox", { name: "Search titles and headings" }).fill("lowering");
  const results = editors.getByRole("list", { name: "Results" });
  await results.getByRole("button", { name: "Lowering", exact: true }).click();
  await expect(page).toHaveURL(/page=sima-reference&at=lowering$/);
  await expect(editors.getByRole("heading", { name: /^Lowering/, level: 2 })).toBeInViewport();
});

test("the Documentation sidebar lists the references", async ({ page, visit }) => {
  await visit({ view: "home" });
  await page.getByRole("navigation", { name: "Sidebar views" }).getByRole("button", { name: "Documentation" }).click();
  await page.getByRole("group", { name: "Formats" }).getByRole("treeitem", { name: /^TTAB/ }).click();
  await expect(page).toHaveURL(/page=formats%2Fttab$/);
  await page.getByRole("group", { name: "Guides" }).getByRole("treeitem", { name: "Mod conflicts" }).click();
  await expect(page).toHaveURL(/page=mod-conflicts$/);
});
