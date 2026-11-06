import { expect, test } from "vitest";
import { groupOf } from "./keys";
import { treeFor, treeRef, treeUri } from "./tree";

test("a tree key carries its owner in the query", () => {
  expect(treeRef("plumb:tree/7F92832C/200A?owner=7f2785fb")).toEqual({
    key: "plumb:tree/7F92832C/200A",
    owner: "7F2785FB",
  });
  expect(treeRef("plumb:BHAV/7F92832C/200A")).toEqual({ key: "plumb:BHAV/7F92832C/200A", owner: null });
  expect(treeUri({ key: "plumb:tree/7F92832C/200A", owner: "7F2785FB" })).toBe(
    "plumb:tree/7F92832C/200A?owner=7F2785FB",
  );
  expect(treeUri({ key: "plumb:tree/7F92832C/200A", owner: null })).toBe("plumb:tree/7F92832C/200A");
});

test("a tree opened from an object runs for it, unless it is the object's own", () => {
  expect(groupOf("plumb:BHAV/7f2785fb/1000")).toBe("7F2785FB");
  expect(treeFor("plumb:BHAV/7F92832C/2010", "7F2785FB")).toBe("plumb:BHAV/7F92832C/2010?owner=7F2785FB");
  expect(treeFor("plumb:BHAV/7F2785FB/1000", "7F2785FB")).toBe("plumb:BHAV/7F2785FB/1000");
  // An object in a package's local group: its own trees are private, a library's run for it by its stem.
  expect(treeRef("plumb:tree/7F92832C/200A?owner=local:TV-Fix").owner).toBe("local:TV-Fix");
  expect(treeFor("plumb:tree/local:TV-Fix/1000", "local:TV-Fix")).toBe("plumb:tree/local:TV-Fix/1000");
  expect(treeFor("plumb:tree/7F92832C/2010", "local:TV-Fix")).toBe("plumb:tree/7F92832C/2010?owner=local:TV-Fix");
  expect(treeFor("plumb:BHAV/7F92832C/2010?owner=7F0C4D39", "7F2785FB")).toBe(
    "plumb:BHAV/7F92832C/2010?owner=7F2785FB",
  );
});
