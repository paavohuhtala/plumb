import type { Locator, Page } from "@playwright/test";
import { LanguageMenuModel } from "./LanguageMenuModel";

/** The status bar along the bottom of the window. */
export class StatusBarModel {
  readonly locator: Locator;

  constructor(readonly page: Page) {
    this.locator = page.getByRole("contentinfo");
  }

  button(name: string | RegExp): Locator {
    return this.locator.getByRole("button", { name });
  }

  /** The game language picker, named by the language shown. */
  languagePicker(native: string): Locator {
    return this.page.getByRole("button", { name: `Game language: ${native}` });
  }

  /** Opens the game language menu from the picker. */
  async openLanguageMenu(native: string): Promise<LanguageMenuModel> {
    await this.languagePicker(native).click();
    const menu = new LanguageMenuModel(this.page);
    await menu.locator.waitFor();
    return menu;
  }
}
