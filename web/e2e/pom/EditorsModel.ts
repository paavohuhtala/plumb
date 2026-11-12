import type { Locator, Page } from "@playwright/test";

/** The editor area: its tabs and the view the focused tab shows. */
export class EditorsModel {
  readonly locator: Locator;
  /** Every editor tab, in every group. */
  readonly tabs: Locator;
  /** The tab strips, one per editor group. */
  readonly tabLists: Locator;
  /** An error a view shows in place of its contents. */
  readonly alert: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("region", { name: "Editors" });
    this.tabs = this.locator.getByRole("tab");
    this.tabLists = this.locator.getByRole("tablist");
    this.alert = this.locator.getByRole("alert");
  }

  tab(name: string | RegExp): Locator {
    return this.locator.getByRole("tab", { name });
  }

  heading(name: string | RegExp): Locator {
    return this.locator.getByRole("heading", { name });
  }

  region(name: string): Locator {
    return this.locator.getByRole("region", { name });
  }
}
