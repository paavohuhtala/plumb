import { expect, test } from "vitest";
import type { LuaFunction } from "../../api/LuaFunction";
import type { LuaOwner } from "../../api/LuaOwner";
import type { LuaOwnerKind } from "../../api/LuaOwnerKind";
import { filterOwners, signature } from "./lua";

const fn = (over: Partial<LuaFunction>): LuaFunction => ({
  id: "plumb:lua/F",
  name: "F",
  call: "function",
  states: ["vm"],
  params: [],
  variadic: false,
  results: 0,
  result_types: [],
  effect: "pure",
  errors: [],
  address: "0x900000",
  ...over,
});
const owner = (name: string, kind: LuaOwnerKind, functions: LuaFunction[]): LuaOwner => ({
  name,
  kind,
  functions,
  constants: [],
});

test("signatures read as Lua calls, with ... for parameters the analysis couldn't recover", () => {
  const globals = owner("", "global", []);
  const world = owner("nWorld", "namespace", []);
  const inventory = owner("Inventory", "class", []);
  expect(
    signature(
      globals,
      fn({ name: "GetTemp", params: [{ index: 1, types: ["integer"] }], results: 1, result_types: ["number"] }),
    ),
  ).toBe("GetTemp(p1: integer) -> number");
  expect(signature(world, fn({ name: "Tile", call: "field", params: [], results: 1 }))).toBe("nWorld.Tile(...) -> any");
  expect(
    signature(
      inventory,
      fn({ name: "add", call: "method", params: [{ index: 1, types: ["integer", "string"] }], variadic: true }),
    ),
  ).toBe("Inventory:add(p1: integer | string, ...)");
  expect(signature(world, fn({ name: "HasStage", call: "field", params: [{ index: 2, types: ["number"] }] }))).toBe(
    "nWorld.HasStage(p1: any, p2: number)",
  );
});

test("the filter keeps matching functions, or a whole owner whose name matches", () => {
  const owners = [
    owner("", "global", [fn({ name: "GetTemp" }), fn({ name: "SetTemp", effect: "frame_write" })]),
    owner("nWorld", "namespace", [fn({ name: "GetSnow" })]),
  ];
  expect(filterOwners(owners, "settemp").map((o) => o.functions.map((f) => f.name))).toEqual([["SetTemp"]]);
  expect(filterOwners(owners, "nworld")[0].functions).toHaveLength(1);
  expect(filterOwners(owners, "frame write").map((o) => o.functions.map((f) => f.name))).toEqual([["SetTemp"]]);
  expect(filterOwners(owners, "")).toBe(owners);
});
