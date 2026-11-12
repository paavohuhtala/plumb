import type { Locator } from "@playwright/test";
import { CompareMenuModel } from "./CompareMenuModel";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";

/** Where the mods collide: a headline of counts, then a group per set of mods, each a head button that opens a
 *  table of its resources (`Conflicts of …`, or `Resources of …` for a patch), and the harmless duplicates. */
export class ConflictsModel {
  readonly locator: Locator;
  /** The counts above the groups. */
  readonly headline: Locator;
  readonly duplicates: GridModel;
  readonly loadMore: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.headline = this.locator.locator("div", { hasText: /^\d+ conflict/ }).first();
    this.duplicates = new GridModel("Harmless duplicates", this.locator, "table");
    this.loadMore = this.locator.getByRole("button", { name: "Load more" });
  }

  /** A group's head, named by its mods or folder. */
  group(name: string | RegExp): Locator {
    return this.locator.getByRole("button", { name: typeof name === "string" ? new RegExp(`^${name}`) : name });
  }

  /** The table of a conflict group, `Conflicts of <group>`. */
  conflicts(group: string | RegExp): GridModel {
    return new GridModel(typeof group === "string" ? `Conflicts of ${group}` : group, this.locator, "table");
  }

  /** The table of a patch group, `Resources of <group>`. */
  resources(group: string | RegExp): GridModel {
    return new GridModel(typeof group === "string" ? `Resources of ${group}` : group, this.locator, "table");
  }

  /** Opens the harmless duplicates' section. */
  async showDuplicates(count: number): Promise<void> {
    await this.locator.getByRole("button", { name: `Harmless duplicates (${count})` }).click();
  }

  /** Opens a row's menu of the versions it can be compared with. */
  async openCompareMenu(row: Locator): Promise<CompareMenuModel> {
    await row.getByRole("button", { name: "Compare with…" }).click();
    const menu = new CompareMenuModel(this.locator.page());
    await menu.items.first().waitFor();
    return menu;
  }
}
