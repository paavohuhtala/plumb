import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";

/** Your game, the first tab: what the install holds and links to its parts. */
export class HomeModel {
  readonly locator: Locator;
  readonly heading: Locator;
  readonly packs: Locator;
  readonly startHere: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.heading = this.locator.getByRole("heading", { name: "Your game" });
    this.packs = this.locator.getByRole("region", { name: "Packs" });
    this.startHere = this.locator.getByRole("region", { name: "Start here" });
  }

  /** A card under Start here, named by its title and then what it says. */
  card(title: string): Locator {
    return this.startHere.getByRole("button", { name: new RegExp(`^${title}`) });
  }
}
