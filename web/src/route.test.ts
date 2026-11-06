import { expect, test } from "vitest";
import { href, parse, sameTab } from "./route";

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
