import type { Locator, Page } from "@playwright/test";

/** The right-hand inspector: what is picked in a list, or the open tab's subject. */
export class InspectorModel {
  readonly locator: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("complementary", { name: "Inspector" });
  }

  heading(name: string | RegExp): Locator {
    return this.locator.getByRole("heading", { name });
  }

  textbox(name: string): Locator {
    return this.locator.getByRole("textbox", { name });
  }

  region(name: string): Locator {
    return this.locator.getByRole("region", { name });
  }
}
