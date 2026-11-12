import type { Locator, Page } from "@playwright/test";

/** The bottom panel: Problems, Output and References, one tab each. */
export class BottomPanelModel {
  readonly locator: Locator;
  /** The Problems tab's list of diagnostics. */
  readonly problems: Locator;
  /** The References tab's list of what uses the shown name. */
  readonly usedBy: Locator;
  /** The References tab's list of what the shown name uses. */
  readonly uses: Locator;

  constructor(page: Page) {
    this.locator = page.getByRole("region", { name: "Bottom panel" });
    this.problems = this.locator.getByRole("list", { name: "Problems" });
    this.usedBy = this.locator.getByRole("region", { name: "Used by" });
    this.uses = this.locator.getByRole("region", { name: "Uses" });
  }

  tab(name: string, selected?: boolean): Locator {
    return this.locator.getByRole("tab", selected === undefined ? { name } : { name, selected });
  }

  tabPanel(name: string): Locator {
    return this.locator.getByRole("tabpanel", { name });
  }

  /** Shows a tab and waits until it is the selected one. */
  async show(name: string): Promise<void> {
    await this.tab(name).click();
    await this.tab(name, true).waitFor();
  }
}
