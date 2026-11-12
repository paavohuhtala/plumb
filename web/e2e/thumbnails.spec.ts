import { expect, test } from "./fixtures";
import { FIX, entries, entry, modDetail, modKey, object } from "./mock";
import { expectImageLoaded } from "./pom/images";

test("objects in palette results show their thumbnail where they have one", async ({ visit, titleBar }) => {
  await visit({ view: "home" });
  const palette = await titleBar.ensureCommandPaletteOpen();
  await palette.search("trottco");
  const hit = palette.result(object.name!).first();
  await expect(hit.locator("img")).toHaveCount(1);
  await expectImageLoaded(hit.locator("img"));
});

test("a package's object definitions and a mod's objects show their thumbnails", async ({
  page,
  visit,
  editors,
  packagePage,
}) => {
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("/api/thumbnail")) asked.push(new URL(r.url()).searchParams.get("key")!);
  });
  const objd = entry(3, "OBJD", 0x41a9, 200, object.name);
  await page.route("**/api/entries?*", (route) =>
    route.fulfill({ json: { ...entries, total: 4, items: [...entries.items, objd] } }),
  );
  await page.route("**/api/mods/package?*", (route) => {
    const detail = modDetail(FIX);
    return route.fulfill({
      json: { ...detail, adds: [...detail.adds, modKey({ key: object.key, name: object.name })] },
    });
  });

  await visit({ view: "package", path: FIX, tab: "resources" });
  await expect(packagePage.resources.row("OBJD").locator("img")).toHaveCount(1);
  // Only the object definition asks for a thumbnail.
  expect(asked).toEqual([object.key]);

  await visit({ view: "package", path: FIX });
  const adds = editors.region("Adds");
  const row = adds.getByRole("row").filter({ hasText: object.name! });
  // Thumbnails load as their rows come into view.
  await row.scrollIntoViewIfNeeded();
  await expectImageLoaded(row.locator("img"));
  await expect(adds.locator("img")).toHaveCount(1);
});
