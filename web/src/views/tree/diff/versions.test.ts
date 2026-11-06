import { expect, test } from "vitest";
import type { History } from "../../../api/History";
import type { LiveCopy } from "../../../api/LiveCopy";
import type { OverrideStack } from "../../../api/OverrideStack";
import { defaultPair, versionsOf } from "./versions";

const copy = (hash: string, pack: string, layer: "game" | "user" = "game"): LiveCopy => ({
  layer,
  package: `${pack}/objects.package`,
  pack,
  rel: layer === "game" ? "TSData/Res/Objects/objects.package" : "Mods/fix.package",
  resource: 0,
  hash,
  same_as_beneath: false,
  changes: null,
});

const history: History = {
  key: "plumb:BHAV/7FD46CD0/118",
  files: [
    {
      rel: "TSData/Res/Objects/objects.package",
      resource: 0,
      versions: [
        { packs: ["Base", "EP1"], hash: "523d", changes: null },
        { packs: ["EP2"], hash: "1a68", changes: null },
      ],
    },
  ],
};

test("versions are named by their packs, and a mod's copy by where it lives", () => {
  const stack: OverrideStack = { key: history.key, copies: [copy("ffff", "", "user"), copy("1a68", "EP2")], others: 0 };
  expect(versionsOf(stack, history)).toEqual([
    { hash: "523d", label: "Base to EP1", inUse: false },
    { hash: "1a68", label: "EP2", inUse: false },
    { hash: "ffff", label: "Mods", inUse: true },
  ]);
});

test("the copy in use is compared with the copy beneath it, or else with the version before it", () => {
  const modded: OverrideStack = {
    key: history.key,
    copies: [copy("ffff", "", "user"), copy("1a68", "EP2")],
    others: 0,
  };
  expect(defaultPair(modded, versionsOf(modded, history))).toEqual(["1a68", "ffff"]);
  const plain: OverrideStack = { key: history.key, copies: [copy("1a68", "EP2")], others: 0 };
  expect(defaultPair(plain, versionsOf(plain, history))).toEqual(["523d", "1a68"]);
  const one: OverrideStack = { key: history.key, copies: [copy("523d", "Base")], others: 0 };
  expect(defaultPair(one, versionsOf(one, { key: history.key, files: [] }))).toEqual([null, "523d"]);
});
