import type { Locator, Page } from "@playwright/test";

/** The game language menu: a radio item per language, named by its own name and the details after it. */
export class LanguageMenuModel {
  readonly locator: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("menu");
  }

  language(native: string): Locator {
    return this.locator.getByRole("menuitemradio", { name: new RegExp(`^${native}`) });
  }

  /** Picks a language; the menu closes. */
  async choose(native: string): Promise<void> {
    await this.language(native).click();
    await this.locator.waitFor({ state: "hidden" });
  }
}
