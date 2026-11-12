import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";

/** The mods in load order: the Mods table and its filters, with the switch to the Conflicts view. */
export class ModListModel {
  readonly locator: Locator;
  readonly mods: GridModel;
  /** Shows only the mods that put something over the game. */
  readonly overTheGame: Locator;
  readonly downloads: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.mods = new GridModel("Mods", this.locator, "table");
    this.overTheGame = this.locator.getByRole("button", { name: "Over the game" });
    this.downloads = this.locator.getByRole("region", { name: "In Downloads" });
  }

  /** A mod's row, by its name. */
  mod(name: string): Locator {
    return this.mods.locator.getByRole("row", { name: new RegExp(name) });
  }

  /** Opens a mod's page from its name in the table. */
  async open(name: string): Promise<void> {
    await this.mods.locator.getByRole("button", { name }).click();
  }

  /** Switches to where the mods collide. */
  async showConflicts(): Promise<void> {
    await this.locator.getByRole("button", { name: "Conflicts" }).click();
  }
}
