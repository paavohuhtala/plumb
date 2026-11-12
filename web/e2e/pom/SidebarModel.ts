import type { Locator, Page } from "@playwright/test";
import { TreeModel } from "./TreeModel";

/** The left sidebar: the activity bar's views and the panel that shows one. The panel is a `complementary` landmark
 *  named by its view's title, so it is asked for by that title. */
export class SidebarModel {
  readonly views: Locator;

  constructor(readonly page: Page) {
    this.views = page.getByRole("navigation", { name: "Sidebar views" });
  }

  /** The panel of the view with this title. */
  view(title: string): Locator {
    return this.page.getByRole("complementary", { name: title, exact: true });
  }

  /** The activity bar's button for a view. */
  viewButton(label: string): Locator {
    return this.views.getByRole("button", { name: label, exact: true });
  }

  /** Shows a view from the activity bar and waits for its panel. */
  async show(label: string, title = label): Promise<Locator> {
    await this.viewButton(label).click();
    const panel = this.view(title);
    await panel.waitFor();
    return panel;
  }

  /** A section of a view's panel, such as Catalog or Formats. */
  section(title: string, name: string): Locator {
    return this.view(title).getByRole("group", { name });
  }

  /** A tree in the panel of the view with this title. */
  tree(title: string, tree: string): TreeModel {
    return new TreeModel(tree, this.view(title));
  }
}
