import { expect, test } from "vitest";
import { diffLines, hunks } from "./lineDiff";

test("a changed line pairs up side by side, and added and removed lines stand alone", () => {
  const a = ["bhav 0x0118 {", "    format 0x8007", "    call idle", "    old", "}"];
  const b = ["bhav 0x0118 {", "    format 0x8009", "    header_flag 0x01", "    call idle", "}"];
  expect(diffLines(a, b)).toEqual([
    { kind: "same", left: 0, right: 0 },
    { kind: "change", left: 1, right: 1 },
    { kind: "add", left: null, right: 2 },
    { kind: "same", left: 2, right: 3 },
    { kind: "del", left: 3, right: null },
    { kind: "same", left: 4, right: 4 },
  ]);
});

test("the same text is all unchanged rows", () => {
  expect(diffLines(["a", "b"], ["a", "b"]).every((r) => r.kind === "same")).toBe(true);
  expect(diffLines([], ["a"])).toEqual([{ kind: "add", left: null, right: 0 }]);
});

test("long unchanged runs fold, keeping context by each change", () => {
  const a = Array.from({ length: 20 }, (_, i) => `line ${i}`);
  const b = a.with(10, "changed");
  const h = hunks(diffLines(a, b), 2);
  expect(h.map((x) => ("folded" in x ? `fold ${x.folded.length}` : `show ${x.rows.length}`))).toEqual([
    "fold 8",
    "show 5",
    "fold 7",
  ]);
});
