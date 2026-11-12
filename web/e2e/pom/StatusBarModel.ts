import type { Locator, Page } from "@playwright/test";

/** The status bar along the bottom of the window. */
export class StatusBarModel {
  readonly locator: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("contentinfo");
  }

  button(name: string | RegExp): Locator {
    return this.locator.getByRole("button", { name });
  }
}
