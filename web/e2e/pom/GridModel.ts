import type { Locator } from "@playwright/test";

/** A data table or grid (a `grid` that keeps the focus, or a plain `table`), found by its name within a scope such as
 *  a view. Its rows are those holding cells, leaving out the header row. */
export class GridModel {
  readonly locator: Locator;
  readonly rows: Locator;
  readonly cells: Locator;
  readonly rowHeaders: Locator;
  /** The cell or row the grid's selection is on. */
  readonly selectedCell: Locator;
  readonly selectedRow: Locator;

  constructor(name: string | RegExp, scope: Locator, role: "grid" | "table" = "grid") {
    this.locator = scope.getByRole(role, { name });
    const page = scope.page();
    this.rows = this.locator.getByRole("row").filter({ has: page.getByRole(role === "grid" ? "gridcell" : "cell") });
    this.cells = this.locator.getByRole(role === "grid" ? "gridcell" : "cell");
    this.rowHeaders = this.locator.getByRole("rowheader");
    this.selectedCell = this.locator.getByRole("gridcell", { selected: true });
    this.selectedRow = this.locator.getByRole("row", { selected: true });
  }

  row(text: string | RegExp): Locator {
    return this.rows.filter({ hasText: text });
  }

  cell(text: string | RegExp): Locator {
    return this.cells.filter({ hasText: text });
  }

  columnHeader(name: string): Locator {
    return this.locator.getByRole("columnheader", { name });
  }

  /** Sorts by a column, or flips its order if it is already the sort. */
  async sortBy(name: string): Promise<void> {
    await this.locator.getByRole("button", { name }).click();
  }
}
