import type { Locator } from "@playwright/test";

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** A sidebar tree, found by its name within a scope. A row's accessible name is its label followed by its count, so
 *  `item(label)` matches names that start with the label. */
export class TreeModel {
  readonly locator: Locator;
  readonly items: Locator;

  constructor(name: string, scope: Locator) {
    this.locator = scope.getByRole("tree", { name });
    this.items = this.locator.getByRole("treeitem");
  }

  item(label: string | RegExp): Locator {
    return this.locator.getByRole("treeitem", {
      name: typeof label === "string" ? new RegExp(`^${escape(label)}`) : label,
    });
  }

  /** Opens a branch with the arrow key and waits until it is open. */
  async expand(label: string): Promise<void> {
    const item = this.item(label);
    await item.press("ArrowRight");
    await item.and(this.locator.page().locator('[aria-expanded="true"]')).waitFor();
  }
}
