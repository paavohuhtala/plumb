import { expect, test } from "vitest";
import { href } from "./route";

test("a key URI goes in the query, escaped", () => {
  expect(href({ view: "resource", key: "plumb:BHAV/7F92832C/200A" })).toBe(
    "/resource?key=plumb%3ABHAV%2F7F92832C%2F200A",
  );
});

test("home is the root", () => {
  expect(href({ view: "home" })).toBe("/");
});
