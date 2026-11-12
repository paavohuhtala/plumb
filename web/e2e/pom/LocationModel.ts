import type { Locator, Page } from "@playwright/test";

/** The breadcrumbs at the top of an editor, each a button that goes there. */
export class LocationModel {
  readonly locator: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("navigation", { name: "Location" });
  }

  crumb(name: string | RegExp): Locator {
    return this.locator.getByRole("button", { name });
  }
}
