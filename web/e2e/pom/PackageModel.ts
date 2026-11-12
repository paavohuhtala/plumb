import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";
import { GridModel } from "./GridModel";

/** A package's page in the editor area: its views (Overview, Resources, Conflicts) and the resources list. */
export class PackageModel {
  readonly locator: Locator;
  readonly views: Locator;
  readonly resources: GridModel;
  readonly type: Locator;
  readonly filter: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.views = this.locator.getByRole("group", { name: "View" });
    this.resources = new GridModel("Resources", this.locator);
    this.type = this.locator.getByRole("combobox", { name: "Type" });
    this.filter = this.locator.getByRole("searchbox", { name: "Filter by name, type or key" });
  }

  /** Switches to one of the page's views. */
  async show(view: "Overview" | "Resources" | "Conflicts"): Promise<void> {
    await this.views.getByRole("button", { name: view }).click();
  }
}
