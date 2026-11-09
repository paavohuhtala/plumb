import { expect, test } from "vitest";
import { href, isRoute, parse, sameTab, type Route } from "./route";

/** One of every kind of route, with and without its optional parts. */
const EVERY: Route[] = [
  { view: "home" },
  { view: "docs" },
  { view: "docs", page: "formats/bhav" },
  { view: "docs", page: "sima-reference", at: "lowering" },
  { view: "catalog", path: "" },
  { view: "catalog", path: "buy/electronics" },
  { view: "package", path: "C:/Game/TSData/Res/Objects/objects.package" },
  { view: "lua" },
  { view: "lua", at: "plumb:lua/nWorld.GetSnowLevel" },
  { view: "mods" },
  { view: "package", path: "C:/Mods/tv-fix.package", tab: "conflicts" },
  { view: "pack", code: "EP4" },
  { view: "pack", code: "EP4", tab: "files" },
  { view: "mods", show: "conflicts" },
  { view: "mods", folder: "Downloads/Hair" },
  { view: "mods", folder: "." },
  { view: "mods", only: "game" },
  { view: "mods", show: "conflicts", group: "plumb:BCON/7F2785FB/1001" },
  { view: "diff", a: "plumb:BHAV/7FD46CD0/118@aa", b: "plumb:BHAV/7FD46CD0/118@bb" },
  { view: "viewer", key: "plumb:OBJD/7F2785FB/41A9" },
  { view: "resource", key: "plumb:STR#/7F2785FB/12D" },
  { view: "resource", key: "plumb:object/3738A2E9", part: "interactions" },
  { view: "resource", key: "plumb:tree/7F92832C/200A?owner=7F2785FB", part: "graph" },
  { view: "resource", key: "plumb:BCON/7F2785FB/1001", part: "copies" },
  { view: "resource", key: "plumb:BHAV/7F2785FB/1000", part: "graph", copy: "b".repeat(32) },
];

test("every route round-trips through its URL, and reads back as a route", () => {
  for (const route of EVERY) {
    const url = new URL(href(route), "http://x");
    expect(parse(url.pathname, url.search)).toEqual(route);
    expect(isRoute(JSON.parse(JSON.stringify(route)))).toBe(true);
  }
  expect(isRoute({ view: "resource" })).toBe(false);
  expect(isRoute({ view: "mods", show: "everything" })).toBe(false);
  expect(isRoute(null)).toBe(false);
});

test("a key URI goes in the query, escaped", () => {
  expect(href({ view: "resource", key: "plumb:BHAV/7F92832C/200A" })).toBe(
    "/resource?key=plumb%3ABHAV%2F7F92832C%2F200A",
  );
});

test("home is the root", () => {
  expect(href({ view: "home" })).toBe("/");
});

test("a catalog route round-trips, and the empty path lists everything", () => {
  const route = { view: "catalog", path: "buy/electronics" } as const;
  const url = new URL(href(route), "http://x");
  expect(parse(url.pathname, url.search)).toEqual(route);
  expect(href({ view: "catalog", path: "" })).toBe("/catalog");
  expect(parse("/catalog", "")).toEqual({ view: "catalog", path: "" });
});

test("an object view round-trips, and the views of one object share a tab", () => {
  const route = { view: "resource", key: "plumb:object/3738A2E9", part: "code" } as const;
  const url = new URL(href(route), "http://x");
  expect(parse(url.pathname, url.search)).toEqual(route);
  expect(parse(url.pathname, url.search.replace("code", "nothing"))).toEqual({ view: "resource", key: route.key });
  expect(sameTab(route, { view: "resource", key: route.key })).toBe(true);
  expect(sameTab(route, { view: "resource", key: "plumb:object/0C1A39B4" })).toBe(false);
});

test("the Lua API round-trips at an owner or a function, and is one tab", () => {
  const route = { view: "lua", at: "plumb:lua/nWorld.GetSnowLevel" } as const;
  const url = new URL(href(route), "http://x");
  expect(parse(url.pathname, url.search)).toEqual(route);
  expect(parse("/lua", "")).toEqual({ view: "lua" });
  expect(parse("/docs", "")).toEqual({ view: "docs" });
  expect(href({ view: "docs" })).toBe("/docs");
  expect(sameTab(route, { view: "lua", at: "Inventory" })).toBe(true);
});
