import { expect, test } from "vitest";
import {
  bareKey,
  bhavKey,
  entityKind,
  groupOf,
  instanceHex,
  keyTitle,
  parseKey,
  referenceKey,
  treeAddress,
  typeOf,
} from "./keys";

test("a key reads as its type, group and instance, without owner or fragment", () => {
  expect(bareKey("plumb:STR#/7F2785FB/12D")).toBe("STR#/7F2785FB/12D");
  expect(parseKey("plumb:STR#/7F2785FB/12D#3")).toEqual({ type: "STR#", group: "7F2785FB", instance: "12D" });
  expect(parseKey("plumb:tree/7f92832c/200A?owner=7F2785FB").instance).toBe("200A");
  expect(typeOf("plumb:TTAB/7F2785FB/8000")).toBe("TTAB");
  expect(groupOf("plumb:BHAV/7f2785fb/1000")).toBe("7F2785FB");
  expect(groupOf("plumb:tree/7f92832c/200A?owner=7F2785FB")).toBe("7F92832C");
  expect(groupOf("plumb:BHAV/local:tv-fix/1000")).toBe("local:tv-fix");
  expect(instanceHex("plumb:BCON/7F2785FB/3")).toBe("0x0003");
  expect(instanceHex("plumb:BHAV/7F2785FB/1000a")).toBe("0x1000A");
});

test("a tab names a key by type and instance, or an entity by its path", () => {
  expect(keyTitle("plumb:BCON/7F2785FB/1001")).toBe("BCON 1001");
  expect(keyTitle("plumb:object/0C1A39B4")).toBe("object/0C1A39B4");
});

test("objects and trees have pages of their own, in either form", () => {
  expect(entityKind("plumb:object/0C1A39B4")).toBe("object");
  expect(entityKind("plumb:OBJD/7F2785FB/41A9")).toBe("object");
  expect(entityKind("plumb:tree/7F2785FB/1000?owner=7F3E3A4F")).toBe("tree");
  expect(entityKind("plumb:BHAV/7F2785FB/1000")).toBe("tree");
  expect(entityKind("plumb:STR#/7F2785FB/12D")).toBe("resource");
});

test("a tree's two forms, upper case and without owner", () => {
  expect(treeAddress("plumb:BHAV/7f61cd20/2005")).toBe("plumb:tree/7F61CD20/2005");
  expect(treeAddress("plumb:tree/7F61CD20/2005?owner=7F2785FB")).toBe("plumb:tree/7F61CD20/2005");
  expect(bhavKey("plumb:tree/7f61cd20/2005?owner=7F2785FB")).toBe("plumb:BHAV/7F61CD20/2005");
  // A package's local group keeps its file stem as written.
  expect(treeAddress("plumb:BHAV/local:TV-Fix/100a")).toBe("plumb:tree/local:TV-Fix/100A");
  expect(bhavKey("plumb:tree/local:TV-Fix/100a?owner=local:TV-Fix")).toBe("plumb:BHAV/local:TV-Fix/100A");
  expect(entityKind("plumb:tree/local:tv-fix/1000")).toBe("tree");
});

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
