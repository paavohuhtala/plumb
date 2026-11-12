import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";
import type { InspectorModel } from "./InspectorModel";

/** Build mode's floors or walls in the editor area: a grid of swatches named by the category shown (`Floors`,
 *  `Carpet`, `Walls`), with its subsort, pack, text and sort controls. */
export class PatternsModel {
  readonly locator: Locator;
  readonly subsort: Locator;
  readonly pack: Locator;
  readonly sort: Locator;
  readonly filter: Locator;

  constructor(
    editors: EditorsModel,
    private readonly inspector: InspectorModel,
  ) {
    this.locator = editors.locator;
    this.subsort = this.locator.getByRole("combobox", { name: "Subsort" });
    this.pack = this.locator.getByRole("combobox", { name: "Pack" });
    this.sort = this.locator.getByRole("combobox", { name: "Sort", exact: true });
    this.filter = this.locator.getByRole("searchbox", { name: "Filter by name, material or GUID" });
  }

  /** The grid of the category shown. */
  grid(name: string): GridModel {
    return new GridModel(name, this.locator);
  }

  /** A pattern's swatch: its texture drawn as the game repeats it. */
  swatch(grid: string, name: string): Locator {
    return this.grid(grid).cell(name).locator("span[data-kind]");
  }

  /** The checkbox that shows the patterns the catalog hides, `Show N not in the catalog`. */
  showHidden(name: string): Locator {
    return this.locator.getByRole("checkbox", { name });
  }

  /** Clicks a pattern and waits for the inspector to show it. */
  async pick(grid: string, name: string): Promise<void> {
    await this.grid(grid).cell(name).click();
    await this.inspector.heading(name).waitFor();
  }
}
