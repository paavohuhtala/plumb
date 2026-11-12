import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";
import type { InspectorModel } from "./InspectorModel";

/** The catalog's list of objects, as a table or a grid of pictures, in the editor area. */
export class CatalogModel {
  readonly locator: Locator;
  readonly objects: GridModel;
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
    this.objects = new GridModel("Objects", this.locator);
    this.grid = this.objects.locator;
    this.rows = this.objects.rows;
    this.cells = this.objects.cells;
    this.filter = this.locator.getByRole("searchbox", { name: "Filter by name, GUID or library" });
    this.pack = this.locator.getByRole("combobox", { name: "Pack" });
  }

  row(text: string | RegExp): Locator {
    return this.objects.row(text);
  }

  columnHeader(name: string): Locator {
    return this.objects.columnHeader(name);
  }

  /** Sorts by a column, or flips its order if it is already the sort. */
  async sortBy(name: string): Promise<void> {
    await this.objects.sortBy(name);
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
