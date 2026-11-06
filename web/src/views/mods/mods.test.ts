import { expect, test } from "vitest";
import type { ModKey } from "../../api/ModKey";
import type { ModPackage } from "../../api/ModPackage";
import { filterMods, keyStatus, modFolder, modName, sharedText } from "./mods";

const mod = (rel: string, over: Partial<ModPackage> = {}): ModPackage => ({
  path: `C:/Downloads/${rel}`,
  rel,
  position: 0,
  entries: 10,
  adds: 10,
  overrides_game: 0,
  conflicts: 0,
  wins: 0,
  identical: 0,
  types: [],
  with: [],
  ...over,
});

test("a package reads as its file name, in its folder", () => {
  expect(modName("Downloads/Hair/longhair.package")).toBe("longhair");
  expect(modFolder("Downloads/Hair/longhair.package")).toBe("Downloads/Hair");
  expect(modFolder("fix.package")).toBe("");
});

test("the filter narrows by name and by what a package does", () => {
  const all = [
    mod("Hair/a.package"),
    mod("Fixes/b.package", { overrides_game: 3 }),
    mod("c.package", { conflicts: 2 }),
  ];
  expect(filterMods(all, "hair", "all").map((p) => p.rel)).toEqual(["Hair/a.package"]);
  expect(filterMods(all, "", "conflicts").map((p) => p.rel)).toEqual(["c.package"]);
  expect(filterMods(all, "", "overrides").map((p) => p.rel)).toEqual(["Fixes/b.package"]);
});

test("shared keys count those that differ, which the conflicts filter keeps", () => {
  const sets = mod("Sets/castle.package", { conflicts: 40, identical: 40 });
  const fix = mod("Fixes/tv.package", { conflicts: 5, identical: 2 });
  expect(sharedText(sets)).toBe("40 shared");
  expect(sharedText(fix)).toBe("5 shared, 3 differ");
  expect(filterMods([sets, fix], "", "conflicts")).toEqual([fix]);
});

const key = (over: Partial<ModKey>): ModKey => ({
  key: "plumb:TXTR/1C0532FA/1",
  name: null,
  type_name: "TXTR",
  wins: false,
  winner: null,
  beneath: null,
  hash: "a",
  same_as_beneath: false,
  ...over,
});

test("a shared key is harmless when identical, else in use or losing to a named mod", () => {
  expect(keyStatus(key({ same_as_beneath: true, wins: true }), modName)).toBe("identical to the copy beneath");
  expect(keyStatus(key({ wins: true }), modName)).toBe("in use");
  expect(keyStatus(key({ winner: "C:/Downloads/Sets/later.package" }), modName)).toBe("loses to later");
});
