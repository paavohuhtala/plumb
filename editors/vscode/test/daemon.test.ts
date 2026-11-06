import { describe, expect, it } from "vitest";

import { next, parseStatus, type State } from "../src/daemon";

describe("the daemon connection", () => {
  it("reads plumb daemon status --json", () => {
    expect(parseStatus("null\n")).toBeUndefined();
    const d = parseStatus('{"port":4000,"token":"t","pid":1,"version":"0.1.0","build":"b"}');
    expect(d?.port).toBe(4000);
    expect(d?.token).toBe("t");
  });

  it("follows hello and indexing events", () => {
    let state: State = { online: false };
    state = next(state, { type: "indexing", layer: "game" });
    expect(state.online).toBe(false);
    state = next(state, { type: "hello", version: "0.1.0" });
    state = next(state, { type: "indexing", layer: "user" });
    expect(state).toEqual({ online: true, version: "0.1.0", indexing: "user" });
    state = next(state, { type: "indexed", layer: "user", read: 1, removed: 0 });
    expect(state).toEqual({ online: true, version: "0.1.0", indexing: undefined });
  });
});
