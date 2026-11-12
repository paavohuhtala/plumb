import type { Locator, Page } from "@playwright/test";

/** The versions a conflict row can be compared with, each named by its mods. */
export class CompareMenuModel {
  readonly locator: Locator;
  readonly items: Locator;

  constructor(readonly page: Page) {
    this.locator = page.getByRole("menu");
    this.items = page.getByRole("menuitem");
  }

  item(name: string): Locator {
    return this.page.getByRole("menuitem", { name });
  }
}
