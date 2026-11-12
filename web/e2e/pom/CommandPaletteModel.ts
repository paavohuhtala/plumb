import type { Locator, Page } from "@playwright/test";

/** The palette, Go to anything: a dialog with a search field, scope buttons and the results as options. */
export class CommandPaletteModel {
  readonly locator: Locator;
  readonly options: Locator;

  constructor(readonly page: Page) {
    this.locator = page.getByRole("dialog", { name: "Go to anything" });
    this.options = this.locator.getByRole("option");
  }

  option(name: string | RegExp): Locator {
    return this.locator.getByRole("option", { name });
  }

  /** The result rows holding this text. */
  result(text: string | RegExp): Locator {
    return this.options.filter({ hasText: text });
  }

  /** Narrows the results to one kind. */
  async scope(name: string): Promise<void> {
    await this.locator.getByRole("button", { name }).click();
  }

  /** Types into the search field, which has the focus while the palette is open. */
  async search(text: string): Promise<void> {
    await this.page.keyboard.type(text);
  }

  /** Closes the palette with Escape and waits for it to go. */
  async close(): Promise<void> {
    await this.page.keyboard.press("Escape");
    await this.locator.waitFor({ state: "hidden" });
  }
}
