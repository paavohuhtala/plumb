import { expect, test } from "vitest";
import type { Package } from "../../api/Package";
import { evidenceText, gameDataText, isGameData, originText, packCounts } from "./gameMods";

const pkg = (over: Partial<Package>): Package => ({
  path: "G:/TS2/TSData/Res/UI/Fix.package",
  layer: "game",
  pack: "Base",
  rel: "Res/UI/Fix.package",
  role: "live",
  position: null,
  size: 0,
  entries: 0,
  error: null,
  provenance: "added",
  confidence: "high",
  evidence: [],
  ...over,
});

test("only a sure verdict goes without probably", () => {
  expect(originText(pkg({}))).toBe("added");
  expect(originText(pkg({ confidence: "medium" }))).toBe("probably added");
  expect(originText(pkg({ provenance: "maxis_replaced", confidence: "low" }))).toBe("probably replaces a Maxis file");
  expect(originText(pkg({ provenance: "unknown", confidence: "high" }))).toBe("probably not Maxis's");
  expect(originText(pkg({ provenance: "maxis" }))).toBeNull();
  expect(originText(pkg({ provenance: null, layer: "user" }))).toBeNull();
});

test("evidence reads as words, a known mod's match only when asked", () => {
  const p = pkg({ evidence: ["known_mod:cep", "date_outlier", "something_new"] });
  expect(evidenceText(p)).toBe("matches a known mod's files, dated unlike the rest of its pack, something_new");
  expect(evidenceText(p, false)).toBe("dated unlike the rest of its pack, something_new");
});

test("packs count in the order they first appear", () => {
  const packs = ["Base", "EP2", "Base"].map((pack) => pkg({ pack }));
  expect(packCounts(packs)).toEqual([
    ["Base", 2],
    ["EP2", 1],
  ]);
});

test("the game's own data in the user folder reads by its template", () => {
  const data = (provenance: Package["provenance"]) => pkg({ layer: "user", rel: "PetBreeds/a.package", provenance });
  expect(isGameData(data("maxis"))).toBe(true);
  expect(isGameData(data(null))).toBe(false);
  expect(isGameData(pkg({}))).toBe(false);
  expect(gameDataText(data("maxis"))).toBe("as the game ships it");
  expect(gameDataText(data("maxis_replaced"))).toBe("changed by the game");
  expect(gameDataText(data("added"))).toBe("yours");
});
