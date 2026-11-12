import { expect, test } from "./fixtures";
import { FIX } from "./mock";
import { GridModel } from "./pom/GridModel";

test("a resource type says what it is on hover, and to assistive technology", async ({ page, visit, packagePage }) => {
  await visit({ view: "package", path: FIX, tab: "resources" });
  const bcon = packagePage.resources.locator.getByText("BCON", { exact: true });
  await expect(bcon).toHaveAttribute("aria-description", "SimAntics constants table");
  const tip = page.getByText("SimAntics constants table", { exact: true });
  await expect(tip).toHaveCount(0);
  // The popup opens once the pointer has moved over the name for a moment.
  const box = (await bcon.boundingBox())!;
  await page.mouse.move(box.x + 6, box.y + 6);
  await page.mouse.move(box.x + 8, box.y + 7);
  await expect(tip).toBeVisible();
  await page.mouse.move(0, 0);
  await expect(tip).toHaveCount(0);
});

test("the type filter and a palette row without a name carry the summary too", async ({ page, visit, packagePage }) => {
  await page.route("**/api/search?*", (route) =>
    route.fulfill({
      json: [
        {
          key: "plumb:BCON/7F2785FB/1001",
          kind: "key",
          text: "",
          index: null,
          language: null,
          layer: "game",
          pack: "Base",
          rel: "Res/Objects/objects.package",
        },
      ],
    }),
  );
  await visit({ view: "package", path: FIX, tab: "resources" });
  await expect(packagePage.type.getByRole("option", { name: /^BCON/ })).toHaveAttribute(
    "title",
    "SimAntics constants table",
  );

  await page.keyboard.press("Control+p");
  await page.keyboard.type("1001");
  const hit = page.getByRole("dialog", { name: "Go to anything" }).getByRole("option");
  await expect(hit.getByText("BCON", { exact: true })).toHaveAttribute("aria-description", "SimAntics constants table");
});

test("a type the daemon has no summary for reads as plain text", async ({ page, visit, packagePage }) => {
  await page.route("**/api/type-summaries", (route) => route.fulfill({ json: [] }));
  await visit({ view: "package", path: FIX, tab: "resources" });
  const bcon = packagePage.resources.locator.getByText("BCON", { exact: true });
  await expect(bcon).toBeVisible();
  await expect(bcon).not.toHaveAttribute("aria-description");
});

test("types show their summary in the conflicts tables and the inspector", async ({ visit, editors, inspector }) => {
  await visit({ view: "mods", show: "conflicts" });
  await editors.locator.getByRole("button", { name: /^tv-fix and tv-set/ }).click();
  const table = new GridModel(/^Conflicts of tv-fix/, editors.locator, "table");
  await expect(table.locator.getByText("BCON", { exact: true })).toHaveAttribute(
    "aria-description",
    "SimAntics constants table",
  );

  await visit({ view: "resource", key: "plumb:TXMT/1C0532FA/FFFFAF94/1948A2C0" });
  await expect(inspector.heading("TXMT").getByText("TXMT")).toHaveAttribute("aria-description", "Material");
});
