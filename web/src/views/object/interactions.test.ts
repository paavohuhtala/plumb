import { expect, test } from "vitest";
import { advertLong, advertShort, otherFlags, who } from "./interactions";

test("ages read as a range when three or more are in a row, and visitors come last", () => {
  expect(who(["visitor", "joinable", "children", "adults", "elders", "teens"])).toBe("Children to elders, visitors");
  expect(who(["adults", "elders"])).toBe("Adults and elders");
  expect(who(["toddlers", "adults", "elders"])).toBe("Toddlers, adults and elders");
});

test("pets read by species", () => {
  expect(who(["visitor", "adult_cats", "puppies", "kittens"])).toBe("Cats and dogs, visitors");
  expect(who(["adults", "adult_small_dogs"])).toBe("Adults and dogs");
});

test("old formats allow adults and children unless excluded", () => {
  expect(who([])).toBe("Children and adults");
  expect(who(["not_children"])).toBe("Adults");
  expect(who(["not_children", "not_adults"])).toBe("");
  expect(who(["not_adults", "visitor"])).toBe("Children, visitors");
});

test("other flags read as words", () => {
  expect(otherFlags(["visitor", "allow_nested", "adults", "bit_2"])).toEqual(["Allow nested", "Bit 2"]);
});

test("advertisements show their groups only when they don't cover every age", () => {
  const all = { motive: "fun", delta: 10, min: 4, groups: ["adult", "child", "toddler", "teen", "elder"] };
  expect(advertShort(all)).toBe("Fun +10");
  expect(advertLong(all)).toBe("Fun +10, min 4");
  expect(advertLong({ ...all, delta: -5, groups: ["adult", "teen"] })).toBe("Fun -5, min 4, for adults and teens");
});
