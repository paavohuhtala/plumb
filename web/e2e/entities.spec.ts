import { expect, test } from "./fixtures";
import { object, tree } from "./mock";

test("an object page reads like the catalog, and its parts open their views", async ({
  page,
  visit,
  titleBar,
  editors,
  location,
  resourcePage,
}) => {
  await visit({ view: "resource", key: object.uri });
  await expect(editors.heading(object.name!)).toBeVisible();
  await expect(editors.locator.getByText("§500")).toBeVisible();
  await expect(editors.locator.getByText("0x3738A2E9")).toBeVisible();
  await expect(resourcePage.region("Catalog")).toContainText("TVs and computers");
  await expect(resourcePage.region("Catalog")).toContainText("Fun4");
  await location.crumb("Electronics").click();
  await expect(page).toHaveURL(/catalog\?path=buy%2Felectronics$/);
  await titleBar.back.click();
  await resourcePage.button(/^Interactions 1 in the pie menu/).click();
  await expect(page).toHaveURL(/part=interactions/);
  await expect(resourcePage.button("Interactions", true)).toHaveAttribute("aria-pressed", "true");
  await resourcePage.show("Overview");
  await expect(editors.heading(object.name!)).toBeVisible();
  await titleBar.back.click();
  await expect(page).toHaveURL(/part=interactions/);
  await expect(editors.tabs).toHaveCount(1);
});

test("an object's colour options show each subset's swatches, the default first", async ({
  page,
  visit,
  resourcePage,
}) => {
  await visit({ view: "resource", key: object.uri });
  const colours = resourcePage.region("Colours");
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

test("an interaction shows in the inspector, and its trees open", async ({ page, visit, inspector, resourcePage }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  const grid = resourcePage.interactions;
  const row = grid.locator.getByRole("row", { name: /Watch/ });
  await expect(row).toContainText("Children to elders, visitors");
  await expect(row).toContainText("Fun +30");
  await row.getByText("50").click();
  await expect(inspector.heading("Watch")).toBeVisible();
  await expect(inspector.locator).toContainText("Fun +30, min 0");
  await grid.locator.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
  await expect(page.getByRole("heading", { name: tree.name! })).toBeVisible();
});

test("Code lists entry points, private trees and the library", async ({ visit, resourcePage }) => {
  await visit({ view: "resource", key: object.uri, part: "code" });
  const library = resourcePage.region("Library");
  await expect(resourcePage.region("Entry points")).toContainText("main");
  await expect(resourcePage.region("Private trees")).toContainText("Function - Main");
  await expect(library.getByRole("row")).toHaveCount(12);
  await library.getByRole("button", { name: "2 more" }).click();
  await expect(library.getByRole("row")).toHaveCount(14);
});

test("Files lists the resources of the object's group", async ({ page, visit, editors }) => {
  await visit({ view: "resource", key: object.uri, part: "files" });
  const files = editors.locator.getByRole("row");
  await expect(files).toHaveCount(object.files.length + 1);
  await files.nth(1).getByRole("button").click();
  await expect(page).toHaveURL(new RegExp(encodeURIComponent(object.files[0].key)));
});

test("a copy the game doesn't use names the one it does", async ({ page, visit, resourcePage }) => {
  const used = { key: "plumb:OBJD/7F2785FB/41AA", name: object.name };
  await page.route("**/api/object?*", (route) => route.fulfill({ json: { ...object, shadowed_by: used } }));
  await visit({ view: "resource", key: object.uri });
  await expect(resourcePage.locator.getByText(/Not in use/)).toBeVisible();
  await resourcePage.button("OBJD/7F2785FB/41AA").click();
  await expect(page).toHaveURL(/OBJD%2F7F2785FB%2F41AA/);
});
