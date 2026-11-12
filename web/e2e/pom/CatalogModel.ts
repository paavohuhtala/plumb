import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";
import type { InspectorModel } from "./InspectorModel";

/** The catalog's list of objects in the editor area: the `Objects` grid, shown as a table or as pictures. */
export class CatalogModel {
  readonly locator: Locator;
  readonly objects: GridModel;
  readonly filter: Locator;
  readonly pack: Locator;

  constructor(
    editors: EditorsModel,
    private readonly inspector: InspectorModel,
  ) {
    this.locator = editors.locator;
    this.objects = new GridModel("Objects", this.locator);
    this.filter = this.locator.getByRole("searchbox", { name: "Filter by name, GUID or library" });
    this.pack = this.locator.getByRole("combobox", { name: "Pack" });
  }

  /** Shows the list as a table or as a grid of pictures. */
  async layout(name: "Table" | "Grid"): Promise<void> {
    await this.locator.getByRole("button", { name }).click();
  }

  /** Clicks the object's row and waits for the inspector to show it. */
  async pick(name: string): Promise<void> {
    await this.objects.row(name).click();
    await this.inspector.heading(name).waitFor();
  }
}
