import { expect, test } from "vitest";
import type { Route } from "../route";
import { canBack, canForward, movedTo, planOpen, pushed, type TabData, type TabsetView } from "./tabs";

const tab = (id: string, route: Route, preview = false) => ({ id, data: { route, preview } satisfies TabData });
const object = (part?: "code"): Route =>
  part ? { view: "resource", key: "plumb:object/3738A2E9", part } : { view: "resource", key: "plumb:object/3738A2E9" };
const pkg: Route = { view: "package", path: "C:/Game/Objects.package" };
const ids = () => {
  let n = 0;
  return () => `new-${n++}`;
};

test("a route replaces the preview tab", () => {
  const sets: TabsetView[] = [{ id: "main", tabs: [tab("a", { view: "home" }), tab("b", pkg, true)] }];
  expect(planOpen(sets, "main", object(), {}, ids())).toEqual({
    kind: "select",
    tabId: "b",
    data: { route: object(), preview: true },
  });
});

test("without a preview tab, a route gets a new preview tab; asked for a new tab, a kept one", () => {
  const sets: TabsetView[] = [{ id: "main", tabs: [tab("a", { view: "home" })] }];
  expect(planOpen(sets, "main", pkg, {}, ids())).toMatchObject({
    kind: "add",
    tab: { id: "new-0", data: { route: pkg, preview: true } },
    tabsetId: "main",
    split: false,
  });
  expect(planOpen(sets, "main", pkg, { newTab: true }, ids())).toMatchObject({
    kind: "add",
    tab: { data: { preview: false } },
  });
});

test("another view of what a tab shows switches that tab, and the same route only selects it", () => {
  const sets: TabsetView[] = [{ id: "main", tabs: [tab("a", object()), tab("b", pkg, true)] }];
  expect(planOpen(sets, "main", object("code"), {}, ids())).toEqual({
    kind: "select",
    tabId: "a",
    data: { route: object("code"), preview: false },
  });
  expect(planOpen(sets, "main", object(), {}, ids())).toEqual({ kind: "select", tabId: "a" });
  // A new tab is asked for: the preview tab stays too.
  expect(planOpen(sets, "main", object(), { newTab: true }, ids())).toMatchObject({ kind: "add" });
});

test("beside opens in the next group, or splits when there is none", () => {
  const one: TabsetView[] = [{ id: "main", tabs: [tab("a", object())] }];
  expect(planOpen(one, "main", pkg, { side: true }, ids())).toMatchObject({
    kind: "add",
    tabsetId: "main",
    split: true,
    focus: true,
  });
  const two: TabsetView[] = [...one, { id: "right", tabs: [] }];
  expect(planOpen(two, "main", pkg, { side: true }, ids())).toMatchObject({ tabsetId: "right", split: false });
  // From the last group, beside is the one before it.
  expect(planOpen(two, "right", pkg, { side: true }, ids())).toMatchObject({ tabsetId: "main" });
});

test("an unknown active group falls back to the first, and no groups plan nothing", () => {
  const sets: TabsetView[] = [{ id: "main", tabs: [tab("b", pkg, true)] }];
  expect(planOpen(sets, undefined, object(), {}, ids())).toMatchObject({ kind: "select", tabId: "b" });
  expect(planOpen([], "main", object(), {}, ids())).toBeNull();
});

test("a new entry after going back drops the ones forward of it", () => {
  let nav = { index: 0, length: 1 };
  expect(canBack(nav)).toBe(false);
  nav = pushed(pushed(nav));
  expect(nav).toEqual({ index: 2, length: 3 });
  nav = movedTo(nav, 1);
  expect([canBack(nav), canForward(nav)]).toEqual([true, true]);
  nav = pushed(nav);
  expect(nav).toEqual({ index: 2, length: 3 });
  expect(canForward(nav)).toBe(false);
});
