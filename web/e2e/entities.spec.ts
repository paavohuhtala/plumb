import { expect, test } from "@playwright/test";
import { mockDaemon, object, tree } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

const open = (key: string) => `/resource?key=${encodeURIComponent(key)}#token=test`;

test("an object page reads like the catalog, and its parts open their views", async ({ page }) => {
  await page.goto(open(object.uri));
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("heading", { name: object.name! })).toBeVisible();
  await expect(editors.getByText("§500")).toBeVisible();
  await expect(editors.getByText("0x3738A2E9")).toBeVisible();
  await expect(editors.getByRole("region", { name: "Catalog" })).toContainText("TVs and computers");
  await expect(editors.getByRole("region", { name: "Catalog" })).toContainText("Fun4");
  await editors.getByRole("navigation", { name: "Location" }).getByRole("button", { name: "Electronics" }).click();
  await expect(page).toHaveURL(/catalog\?path=buy%2Felectronics$/);
  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await editors.getByRole("button", { name: /^Interactions 1 in the pie menu/ }).click();
  await expect(page).toHaveURL(/part=interactions/);
  await expect(editors.getByRole("button", { name: "Interactions", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await page.getByRole("button", { name: "Overview" }).click();
  await expect(editors.getByRole("heading", { name: object.name! })).toBeVisible();
  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await expect(page).toHaveURL(/part=interactions/);
  await expect(page.getByRole("region", { name: "Editors" }).getByRole("tab")).toHaveCount(1);
});

test("an object's colour options show each subset's swatches, the default first", async ({ page }) => {
  await page.goto(open(object.uri));
  const colours = page.getByRole("region", { name: "Colours" });
  const body = colours.getByRole("region", { name: "body" });
  await expect(body.getByRole("listitem").first()).toContainText("woodDefault");
  await expect(colours.getByRole("region", { name: "screen" })).toHaveCount(0);
  await expect(colours.getByRole("img")).toHaveCount(1);
  expect(
    await colours
      .getByRole("img")
      .first()
      .evaluate((img: HTMLImageElement) => img.naturalWidth),
  ).toBeGreaterThan(0);
  await colours.getByRole("button", { name: "black" }).click();
  await expect(page).toHaveURL(/key=plumb%3AMMAT%2F7F2785FB%2F3/);
});

test("an interaction shows in the inspector, and its trees open", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}&part=interactions#token=test`);
  const grid = page.getByRole("grid", { name: "Interactions" });
  const row = grid.getByRole("row", { name: /Watch/ });
  await expect(row).toContainText("Children to elders, visitors");
  await expect(row).toContainText("Fun +30");
  await row.getByText("50").click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "Watch" })).toBeVisible();
  await expect(inspector).toContainText("Fun +30, min 0");
  await grid.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
  await expect(page.getByRole("heading", { name: tree.name! })).toBeVisible();
});

test("Code lists entry points, private trees and the library", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}&part=code#token=test`);
  const library = page.getByRole("region", { name: "Library" });
  await expect(page.getByRole("region", { name: "Entry points" })).toContainText("main");
  await expect(page.getByRole("region", { name: "Private trees" })).toContainText("Function - Main");
  await expect(library.getByRole("row")).toHaveCount(12);
  await library.getByRole("button", { name: "2 more" }).click();
  await expect(library.getByRole("row")).toHaveCount(14);
});

test("Files lists the resources of the object's group", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent(object.uri)}&part=files#token=test`);
  const files = page.getByRole("region", { name: "Editors" }).getByRole("row");
  await expect(files).toHaveCount(object.files.length + 1);
  await files.nth(1).getByRole("button").click();
  await expect(page).toHaveURL(new RegExp(encodeURIComponent(object.files[0].key)));
});

test("a copy the game doesn't use names the one it does", async ({ page }) => {
  const used = { key: "plumb:OBJD/7F2785FB/41AA", name: object.name };
  await page.route("**/api/object?*", (route) => route.fulfill({ json: { ...object, shadowed_by: used } }));
  await page.goto(open(object.uri));
  await expect(page.getByText(/Not in use/)).toBeVisible();
  await page.getByRole("button", { name: "OBJD/7F2785FB/41AA" }).click();
  await expect(page).toHaveURL(/OBJD%2F7F2785FB%2F41AA/);
});
