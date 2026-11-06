import { expect, test } from "vitest";
import { moveFor } from "./grid";

test("keys move the selection within the rows", () => {
  expect(moveFor("ArrowDown", -1, 5)).toBe(0);
  expect(moveFor("ArrowDown", 4, 5)).toBe(4);
  expect(moveFor("ArrowUp", 0, 5)).toBe(0);
  expect(moveFor("ArrowUp", -1, 5)).toBe(0);
  expect(moveFor("Home", 3, 5)).toBe(0);
  expect(moveFor("End", 0, 5)).toBe(4);
  expect(moveFor("a", 0, 5)).toBeUndefined();
});

test("Page Up and Down move a page, only where there is one", () => {
  expect(moveFor("PageDown", 0, 100, 10)).toBe(10);
  expect(moveFor("PageDown", 95, 100, 10)).toBe(99);
  expect(moveFor("PageUp", 5, 100, 10)).toBe(0);
  expect(moveFor("PageDown", 0, 100)).toBeUndefined();
});
