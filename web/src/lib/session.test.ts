import { expect, test } from "vitest";
import { reconnectDelay } from "./session";

test("reconnecting backs off from a second to half a minute", () => {
  expect([0, 1, 2, 3, 4, 5, 6, 20].map(reconnectDelay)).toEqual([1000, 2000, 4000, 8000, 16000, 30000, 30000, 30000]);
});
