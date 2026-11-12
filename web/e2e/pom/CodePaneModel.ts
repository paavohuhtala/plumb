import type { Locator } from "@playwright/test";

/** A tree's code, Sima or Assembly: a region named by its syntax. Names in the code are buttons, the selected line or
 *  node carries `data-selected`, and comments and names are edited in textboxes inline. */
export class CodePaneModel {
  readonly locator: Locator;
  readonly selected: Locator;

  constructor(syntax: "Sima" | "Assembly", scope: Locator) {
    this.locator = scope.getByRole("region", { name: syntax });
    this.selected = this.locator.locator("[data-selected]");
  }

  /** A name in the code: a tree, a variable or a constant. */
  name(text: string): Locator {
    return this.locator.getByRole("button", { name: text });
  }

  text(text: string): Locator {
    return this.locator.getByText(text);
  }

  textbox(name: string): Locator {
    return this.locator.getByRole("textbox", { name });
  }
}
