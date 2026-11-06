import { expect, test } from "vitest";
import type { ObjectSummary } from "../../api/ObjectSummary";
import { firstDesc, guidOf, matches, money, needName, packOf, rating, sortObjects } from "./objects";

const obj = (name: string, extra: Partial<ObjectSummary> = {}): ObjectSummary => ({
  key: `plumb:OBJD/7F000000/${name.length}`,
  uri: "plumb:object/3738A2E9",
  name,
  name_en: null,
  definition: null,
  category: "buy/electronics",
  price: 100,
  pack: "Base",
  layer: "game",
  library: null,
  ratings: [],
  ...extra,
});

test("values read as the catalog writes them", () => {
  expect(money(1250)).toBe("§1,250");
  expect(needName("fun")).toBe("Fun");
  expect(needName("unknown")).toBe("unknown");
  expect(rating(obj("TV", { ratings: [{ need: "fun", value: 4 }] }), "fun")).toBe(4);
  expect(rating(obj("TV"), "fun")).toBe(0);
  expect(packOf(obj("TV", { pack: null, layer: "user" }))).toBe("Downloads");
  expect(guidOf(obj("TV"))).toBe("0x3738A2E9");
});

test("numbers sort largest first when picked, text A to Z, packs by number, ties by name", () => {
  expect(firstDesc("price")).toBe(true);
  expect(firstDesc("need:fun")).toBe(true);
  expect(firstDesc("name")).toBe(false);
  const list = [obj("b", { price: 5, pack: "EP10" }), obj("a", { price: 5, pack: "EP2" }), obj("c", { price: 9 })];
  const names = (key: Parameters<typeof sortObjects>[1]) => sortObjects(list, key, (p) => p).map((o) => o.name);
  expect(names({ key: "price", desc: true })).toEqual(["c", "a", "b"]);
  expect(names({ key: "name", desc: false })).toEqual(["a", "b", "c"]);
  expect(names({ key: "pack", desc: false })).toEqual(["c", "a", "b"]);
});

test("the filter looks in names, the definition, GUID and library", () => {
  const tv = obj("Televisión", { name_en: "Television", definition: "tv_cheap", library: "Electronics globals" });
  expect(matches(tv, "television")).toBe(true);
  expect(matches(tv, "tv_cheap")).toBe(true);
  expect(matches(tv, "3738a2")).toBe(true);
  expect(matches(tv, "globals")).toBe(true);
  expect(matches(tv, "stereo")).toBe(false);
});
