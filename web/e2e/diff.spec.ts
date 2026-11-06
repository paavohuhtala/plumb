import { expect, test } from "@playwright/test";
import { MOD, OLDER, mockDaemon, object } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

const open = (key: string) => `/resource?key=${encodeURIComponent(key)}#token=test`;

test("a resource's versions compare as text, the changed part of a line marked", async ({ page }) => {
  await page.goto(open("plumb:BCON/7F2785FB/1001"));
  await page.getByRole("region", { name: "Editors" }).getByRole("button", { name: "Compare", exact: true }).click();
  await expect(page).toHaveURL(/part=compare/);
  const compare = page.getByRole("region", { name: "Compare versions" });
  await expect(compare.getByRole("combobox", { name: "Older version" })).toHaveValue(OLDER);
  const diff = compare.getByRole("region", { name: "Differences" });
  await expect(diff).toContainText("values = [1, 2]");
  await expect(diff).toContainText("values = [1, 3]");
  await expect(diff.getByText("2", { exact: true })).toBeVisible();
  await expect(compare.getByRole("group", { name: "Syntax" })).toHaveCount(0);
});

test("a mod's copy compares with the game's copy beneath it", async ({ page }) => {
  await page.goto(open("plumb:STR#/7F2785FB/012D"));
  await page.getByRole("button", { name: "Copies" }).click();
  await page.getByRole("button", { name: "Compare with the game's" }).click();
  await expect(page).toHaveURL(new RegExp(`/diff\\?a=.*${"0".repeat(32)}&b=.*${MOD}`));
  const diff = page.getByRole("region", { name: "Editors" }).getByRole("region", { name: "Differences" });
  await expect(diff).toContainText('value = "Watch Movie Now"');
  await expect(diff).toContainText('value = "Watch Movie"');
  await expect(page.getByRole("tab", { name: "Compare" })).toBeVisible();
});

test("an object the game doesn't use compares with the one it does", async ({ page }) => {
  const used = { key: "plumb:OBJD/7F2785FB/41AA", name: object.name };
  await page.route("**/api/object?*", (route) => route.fulfill({ json: { ...object, shadowed_by: used } }));
  await page.goto(open(object.uri));
  await page.getByRole("button", { name: "Compare", exact: true }).click();
  await expect(page).toHaveURL(/\/diff\?a=plumb%3AOBJD%2F7F2785FB%2F41A9&b=plumb%3AOBJD%2F7F2785FB%2F41AA$/);
  await expect(page.getByText("No differences.")).toBeVisible();
});
