import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";

/** The mods in the game folder, above Downloads in the mod list: a table grouped by known mod, each package's row
 *  saying what it is to the game. */
export class GameModsModel {
  readonly locator: Locator;
  readonly packages: GridModel;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator.getByRole("region", { name: "In the game folder" });
    this.packages = new GridModel("Game folder packages", this.locator, "table");
  }

  /** A known mod's group of rows. */
  group(name: string): Locator {
    return this.packages.locator.getByRole("rowgroup").filter({ hasText: name });
  }

  /** A package's row, by its file name. */
  package(name: string): Locator {
    return this.packages.locator.getByRole("row", { name: new RegExp(name) });
  }
}
