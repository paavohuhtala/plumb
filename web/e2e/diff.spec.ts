import { expect, test } from "./fixtures";
import { LIGHTING, MATERIAL, MOD, OLDER, object } from "./mock";

test("a resource's versions compare as text, the changed part of a line marked", async ({
  page,
  visit,
  resourcePage,
  diff,
}) => {
  await visit({ view: "resource", key: "plumb:BCON/7F2785FB/1001" });
  await resourcePage.show("Compare");
  await expect(page).toHaveURL(/part=compare/);
  await expect(diff.olderVersion).toHaveValue(OLDER);
  await expect(diff.differences).toContainText("values = [1, 2]");
  await expect(diff.differences).toContainText("values = [1, 3]");
  await expect(diff.differences.getByText("2", { exact: true })).toBeVisible();
  await expect(diff.compare.getByRole("group", { name: "Syntax" })).toHaveCount(0);
});

test("a mod's copy compares with the game's copy beneath it", async ({ page, visit, editors, resourcePage, diff }) => {
  await visit({ view: "resource", key: "plumb:STR#/7F2785FB/012D" });
  await resourcePage.button("Copies").click();
  await resourcePage.button("Compare with the game's").click();
  await expect(page).toHaveURL(new RegExp(`/diff\\?a=.*${"0".repeat(32)}&b=.*${MOD}`));
  await expect(diff.differences).toContainText('value = "Watch Movie Now"');
  await expect(diff.differences).toContainText('value = "Watch Movie"');
  await expect(editors.tab("Compare")).toBeVisible();
});

test("an object the game doesn't use compares with the one it does", async ({ page, visit, resourcePage }) => {
  const used = { key: "plumb:OBJD/7F2785FB/41AA", name: object.name };
  await page.route("**/api/object?*", (route) => route.fulfill({ json: { ...object, shadowed_by: used } }));
  await visit({ view: "resource", key: object.uri });
  await resourcePage.show("Compare");
  await expect(page).toHaveURL(/\/diff\?a=plumb%3AOBJD%2F7F2785FB%2F41A9&b=plumb%3AOBJD%2F7F2785FB%2F41AA$/);
  await expect(resourcePage.locator.getByText("No differences.")).toBeVisible();
});

const sides = (key: string) => ({
  view: "diff" as const,
  a: `${key}@${"a".repeat(32)}`,
  b: `${key}@${"b".repeat(32)}`,
});

test("a resource without a text form compares as bytes, with a hex dump around a small change", async ({
  visit,
  editors,
  diff,
}) => {
  await visit(sides(MATERIAL));
  await expect(diff.differences).toContainText("Binary resource, 33 bytes differ (125 vs 138 bytes)");
  await expect(editors.locator).not.toContainText("No differences");

  const dump = diff.bytes;
  // The window starts at its offset, 16 bytes a row, 64 bytes in all.
  await expect(dump.getByRole("row")).toHaveCount(5);
  await expect(dump.getByRole("rowheader").first()).toHaveText("00000020");
  // The bytes in each side's changed span are marked, in the hex and in the text beside it: 20 on the left, 33 on
  // the right.
  await expect(dump.locator("td:nth-child(2) [data-changed]")).toHaveCount(20);
  await expect(dump.locator("td:nth-child(3) [data-changed]")).toHaveCount(20);
  await expect(dump.locator("td:nth-child(4) [data-changed]")).toHaveCount(33);
  await expect(dump.locator("td:nth-child(5) [data-changed]")).toHaveCount(33);
});

test("a large change shows only how much differs", async ({ visit, diff }) => {
  await visit(sides(LIGHTING));
  await expect(diff.differences).toContainText("Binary resource, 4,878 bytes differ (14,449 vs 9,571 bytes)");
  await expect(diff.differences.getByRole("table")).toHaveCount(0);
});

test("identical bytes say there are no differences", async ({ page, visit, editors }) => {
  await page.route("**/api/compare/bytes?*", (route) =>
    route.fulfill({
      json: { a_size: 125, b_size: 125, from: 0, a_span: 0, b_span: 0, differing: 0, window: null },
    }),
  );
  await visit(sides(MATERIAL));
  await expect(editors.locator.getByText("No differences.")).toBeVisible();
});

test("text that reads the same but whose copies differ is compared as bytes, not called the same", async ({
  visit,
  editors,
  diff,
}) => {
  await visit(sides("plumb:STR#/7F2785FB/0300"));
  await expect(diff.differences).toContainText("Binary resource");
  await expect(editors.locator).not.toContainText("No differences");
});

const lines = (prefix: string) => Array.from({ length: 3000 }, (_, i) => `${prefix} ${i}`).join("\n");

test("texts that differ throughout are too large to compare, and say so", async ({ page, visit, editors }) => {
  await page.route("**/api/read?*", (route) => {
    const url = new URL(route.request().url());
    return route.fulfill({
      json: {
        key: url.searchParams.get("key"),
        path: "x.toml",
        form: "toml",
        text: lines(url.searchParams.get("copy")?.startsWith("a") ? "left" : "right"),
        note: null,
        size: 1,
        layer: "user",
        package: "x.package",
      },
    });
  });
  await visit(sides("plumb:BCON/7F2785FB/1001"));
  await expect(editors.locator).toContainText("Too large to compare");
});
