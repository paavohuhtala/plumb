import { describe, expect, it } from "vitest";
import { fitColumns, type Column } from "./DataTable";

const col = (id: string, rest: Partial<Column<unknown>> = {}): Column<unknown> => ({ id, cell: () => null, ...rest });
const ids = (cols: readonly Column<unknown>[]) => cols.map((c) => c.id);

describe("fitColumns", () => {
  const columns = [
    col("order", { width: 70, drop: 2 }),
    col("name", { minWidth: 200 }),
    col("size", { width: 100, drop: 1 }),
    col("kind", { width: 100 }),
  ];

  it("keeps every column that fits, and all before the width is known", () => {
    expect(ids(fitColumns(columns, 470))).toEqual(["order", "name", "size", "kind"]);
    expect(ids(fitColumns(columns, 0))).toEqual(["order", "name", "size", "kind"]);
  });

  it("drops ranked columns lowest first until the rest fit", () => {
    expect(ids(fitColumns(columns, 400))).toEqual(["order", "name", "kind"]);
    expect(ids(fitColumns(columns, 300))).toEqual(["name", "kind"]);
  });

  it("keeps unranked columns even when they don't fit", () => {
    expect(ids(fitColumns(columns, 100))).toEqual(["name", "kind"]);
  });

  it("gives a column without a width its default least", () => {
    expect(ids(fitColumns([col("a"), col("b", { width: 50, drop: 1 })], 200))).toEqual(["a"]);
  });
});
