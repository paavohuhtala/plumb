import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";

/** A mod's page beyond the package page's frame: what it shares with other mods (Conflicts) and what it adds and
 *  puts over the game (Overview), each a region. */
export class ModDetailModel {
  readonly locator: Locator;
  readonly sharesKeysWith: Locator;
  readonly sharedWithOthers: Locator;
  readonly overTheGame: Locator;
  readonly adds: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.sharesKeysWith = this.locator.getByRole("region", { name: "Shares keys with" });
    this.sharedWithOthers = this.locator.getByRole("region", { name: "Shared with other mods" });
    this.overTheGame = this.locator.getByRole("region", { name: "Over the game" });
    this.adds = this.locator.getByRole("region", { name: "Adds" });
  }

  /** The checkbox under Shared with other mods that shows the keys whose copy is the same as the one beneath. */
  showIdentical(name: string): Locator {
    return this.sharedWithOthers.getByRole("checkbox", { name });
  }
}
