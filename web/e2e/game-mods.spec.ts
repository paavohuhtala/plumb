import { expect, test } from "./fixtures";
import { CAS, CEP } from "./mock";

test("mods in the game folder list above Downloads, saying what each is", async ({ page, visit }) => {
  await visit({ view: "mods" });
  const game = page.getByRole("region", { name: "In the game folder" });
  const table = game.getByRole("table", { name: "Game folder packages" });
  await expect(table.getByRole("rowgroup").filter({ hasText: "Color Enable Package" })).toContainText(
    "_EnableColorOptionsMMAT",
  );
  await expect(table.getByRole("row", { name: /_EnableColorOptionsMMAT/ })).toContainText("Added");
  const cas = table.getByRole("row", { name: /CAS!/ });
  await expect(cas).toContainText(`${CAS.pack}4Probably replaces a Maxis file`);
  await expect(cas.getByTitle("Differs from the copies in other packs")).toBeVisible();
  await expect(game).toContainText("Premade neighbourhoods with other dates: Base 2, EP1 1");
  await expect(page.getByRole("region", { name: "In Downloads" }).getByRole("table", { name: "Mods" })).toBeVisible();

  await cas.getByRole("button", { name: "CAS!" }).click();
  await expect(page).toHaveURL(/\/package\?path=.*CAS%21.package$/);
  await expect(page.getByRole("region", { name: "Editors" })).toContainText(
    "Probably replaces a Maxis file: differs from the copies in other packs.",
  );
});

test("a known mod's package names the mod", async ({ page, visit }) => {
  await visit({ view: "package", path: CEP.path });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors).toContainText("Added, part of Color Enable Package: dated unlike the rest of its pack.");
  await editors.getByRole("button", { name: "Mods in the game folder" }).click();
  await expect(page).toHaveURL(/\/mods\?only=game$/);
});
