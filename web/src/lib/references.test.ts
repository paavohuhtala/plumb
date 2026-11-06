import { expect, test } from "vitest";
import { referenceKey } from "./references";

test("a name's target becomes the resource it names", () => {
  expect(referenceKey("plumb:tree/7F61CD20/2005")).toBe("plumb:BHAV/7F61CD20/2005");
  expect(referenceKey("plumb:tree/7F61CD20/1004?owner=7F2785FB")).toBe("plumb:BHAV/7F61CD20/1004");
  expect(referenceKey("plumb:BCON/7FD46CD0/13C#5")).toBe("plumb:BCON/7FD46CD0/13C");
  expect(referenceKey("plumb:STR#/7F61CD20/12D#3")).toBe("plumb:STR#/7F61CD20/12D");
  expect(referenceKey("plumb:STR#/7F61CD20/12D")).toBe("plumb:STR#/7F61CD20/12D");
});

test("places in a tree, fields and primitives have no references of their own", () => {
  expect(referenceKey("plumb:tree/7F61CD20/2005#local[0]@n17")).toBeNull();
  expect(referenceKey("plumb:tree/7F61CD20/2005#n13")).toBeNull();
  expect(referenceKey("plumb:field/12/21")).toBeNull();
  expect(referenceKey("plumb:primitive/7C")).toBeNull();
});
