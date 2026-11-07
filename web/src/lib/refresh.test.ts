import { expect, test } from "vitest";
import { staleAfter } from "./refresh";

test("an index update that read and removed nothing leaves the page as it is", () => {
  expect(staleAfter({ type: "indexed", layer: "user", read: 0, removed: 0 }, false)).toBeNull();
  expect(staleAfter({ type: "hello", version: "1" }, false)).toBeNull();
  expect(staleAfter({ type: "indexing", layer: "game" }, false)).toBeNull();
});

test("a change to the indexes makes what is read from them stale, not the game's API or the docs", () => {
  for (const event of [
    { type: "indexed", layer: "game", read: 3, removed: 0 },
    { type: "indexed", layer: "user", read: 0, removed: 1 },
    { type: "resync" },
  ] as const) {
    const stale = staleAfter(event, false)!;
    expect(stale(["mods"])).toBe(true);
    expect(stale(["entries", "x"])).toBe(true);
    expect(stale(["lua"])).toBe(false);
    expect(stale(["type-summaries"])).toBe(false);
    expect(stale(["languages"])).toBe(false);
  }
});

test("a reconnect refreshes as a resync does", () => {
  expect(staleAfter({ type: "hello", version: "1" }, true)!(["mods"])).toBe(true);
});
