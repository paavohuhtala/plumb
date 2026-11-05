import { expect, test } from "vitest";
import { href, parse } from "./route";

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
