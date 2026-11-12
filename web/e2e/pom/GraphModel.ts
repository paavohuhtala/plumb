import type { Locator } from "@playwright/test";

/** A tree's graph: blocks of nodes in a region named Graph. Nodes carry `data-node`, and the selected ones
 *  `data-selected`. */
export class GraphModel {
  readonly locator: Locator;
  /** Whatever is selected, the block and its node; the node is the last. */
  readonly selected: Locator;
  readonly selectedNode: Locator;

  constructor(scope: Locator) {
    this.locator = scope.getByRole("region", { name: "Graph" });
    this.selected = this.locator.locator("[data-selected]");
    this.selectedNode = this.locator.locator("[data-node][data-selected]");
  }

  text(text: string, exact?: boolean): Locator {
    return this.locator.getByText(text, exact === undefined ? undefined : { exact });
  }
}
