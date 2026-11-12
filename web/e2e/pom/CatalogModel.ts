import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import type { InspectorModel } from "./InspectorModel";

/** The catalog's list of objects, as a table or a grid of pictures, in the editor area. Its rows are the grid rows
 *  that hold cells, leaving out the header row. */
export class CatalogModel {
  readonly locator: Locator;
  readonly grid: Locator;
  readonly rows: Locator;
  readonly cells: Locator;
  readonly filter: Locator;
  readonly pack: Locator;

  constructor(
    editors: EditorsModel,
    private readonly inspector: InspectorModel,
  ) {
    this.locator = editors.locator;
    this.grid = this.locator.getByRole("grid", { name: "Objects" });
    this.rows = this.grid.getByRole("row").filter({ has: this.locator.page().getByRole("gridcell") });
    this.cells = this.grid.getByRole("gridcell");
    this.filter = this.locator.getByRole("searchbox", { name: "Filter by name, GUID or library" });
    this.pack = this.locator.getByRole("combobox", { name: "Pack" });
  }

  row(text: string | RegExp): Locator {
    return this.rows.filter({ hasText: text });
  }

  columnHeader(name: string): Locator {
    return this.grid.getByRole("columnheader", { name });
  }

  /** Sorts by a column, or flips its order if it is already the sort. */
  async sortBy(name: string): Promise<void> {
    await this.grid.getByRole("button", { name }).click();
  }

  /** Shows the list as a table or as a grid of pictures. */
  async layout(name: "Table" | "Grid"): Promise<void> {
    await this.locator.getByRole("button", { name }).click();
  }

  /** Clicks the object's row and waits for the inspector to show it. */
  async pick(name: string): Promise<void> {
    await this.row(name).click();
    await this.inspector.heading(name).waitFor();
  }
}
