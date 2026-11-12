import { expect, test } from "./fixtures";
import { CAS, CEP } from "./mock";

test("mods in the game folder list above Downloads, saying what each is", async ({
  page,
  visit,
  editors,
  modList,
  gameMods,
}) => {
  await visit({ view: "mods" });
  await expect(gameMods.group("Color Enable Package")).toContainText("_EnableColorOptionsMMAT");
  await expect(gameMods.package("_EnableColorOptionsMMAT")).toContainText("Added");
  const cas = gameMods.package("CAS!");
  await expect(cas).toContainText(`${CAS.pack}4Probably replaces a Maxis file`);
  await expect(cas.getByTitle("Differs from the copies in other packs")).toBeVisible();
  await expect(gameMods.locator).toContainText("Premade neighbourhoods with other dates: Base 2, EP1 1");
  await expect(modList.downloads.getByRole("table", { name: "Mods" })).toBeVisible();

  await cas.getByRole("button", { name: "CAS!" }).click();
  await expect(page).toHaveURL(/\/package\?path=.*CAS%21.package$/);
  await expect(editors.locator).toContainText(
    "Probably replaces a Maxis file: differs from the copies in other packs.",
  );
});

test("a known mod's package names the mod", async ({ page, visit, editors }) => {
  await visit({ view: "package", path: CEP.path });
  await expect(editors.locator).toContainText(
    "Added, part of Color Enable Package: dated unlike the rest of its pack.",
  );
  await editors.locator.getByRole("button", { name: "Mods in the game folder" }).click();
  await expect(page).toHaveURL(/\/mods\?only=game$/);
});
