import { expect, test } from "./fixtures";
import { object } from "./mock";

test("a failed request shows the daemon's message as an alert, not a page that loads forever", async ({
  page,
  visit,
}) => {
  await page.route("**/api/object?*", (route) =>
    route.fulfill({ status: 404, json: { message: "plumb:object/3738A2E9 isn't loaded" } }),
  );
  await visit({ view: "resource", key: object.uri });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("alert")).toHaveText("plumb:object/3738A2E9 isn't loaded");
  await expect(editors.locator("[aria-busy]")).toHaveCount(0);
});

test("a failed list in the sidebar says why", async ({ page, visit }) => {
  await page.route("**/api/catalog*", (route) => route.fulfill({ status: 500, json: { message: "index is busy" } }));
  await visit({ view: "home" });
  await expect(page.getByRole("region", { name: "Catalog" }).getByRole("alert")).toHaveText("index is busy");
});
