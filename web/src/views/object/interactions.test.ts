import { expect, test } from "vitest";
import { advertLong, advertShort, otherFlags, whoText } from "./interactions";

test("ages read as a range when three or more are in a row, and visitors come last", () => {
  expect(whoText(["adults", "children", "teens", "elders"], ["visitor", "can_join"])).toBe(
    "Children to elders, visitors",
  );
  expect(whoText(["adults", "elders"], [])).toBe("Adults and elders");
  expect(whoText(["adults", "elders", "toddlers"], [])).toBe("Toddlers, adults and elders");
  expect(whoText([], ["visitor"])).toBe("");
});

test("animals read by species", () => {
  expect(whoText(["adult_cats", "puppies", "kittens"], ["visitor"])).toBe("Cats and dogs, visitors");
  expect(whoText(["adults", "adult_big_dogs", "elder_small_dogs"], [])).toBe("Adults and dogs");
});

test("other flags read as words", () => {
  expect(otherFlags(["visitor", "allow_subqueue", "adults", "not_children", "bit_3"])).toEqual([
    "Allow subqueue",
    "Bit 3",
  ]);
});

test("advertisements show their groups only when they don't cover every age", () => {
  const all = { motive: "fun", delta: 10, min: 4, groups: ["adult", "child", "toddler", "teen", "elder"] };
  expect(advertShort(all)).toBe("Fun +10");
  expect(advertLong(all)).toBe("Fun +10, min 4");
  expect(advertLong({ ...all, delta: -5, groups: ["adult", "teen"] })).toBe("Fun -5, min 4, for adults and teens");
});
