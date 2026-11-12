import type { Locator, Page } from "@playwright/test";

/** The menu of objects a shared tree can be read for, and All users. */
export class ReadForMenuModel {
  readonly locator: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("menu");
  }

  /** Reads the tree for an object, or for All users; the menu closes. */
  async choose(name: string): Promise<void> {
    await this.locator.getByRole("menuitemradio", { name }).click();
    await this.locator.waitFor({ state: "hidden" });
  }
}
