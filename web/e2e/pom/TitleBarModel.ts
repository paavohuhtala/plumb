import type { Locator, Page } from "@playwright/test";
import { CommandPaletteModel } from "./CommandPaletteModel";

/** The title bar: back and forward, the palette's search button, and the toggles for the regions and the theme.
 *  Its buttons are named by their labels, shortcuts included. */
export class TitleBarModel {
  readonly back: Locator;
  readonly forward: Locator;
  readonly search: Locator;
  readonly theme: Locator;

  constructor(readonly page: Page) {
    this.back = page.getByRole("button", { name: "Back (Alt+Left)" });
    this.forward = page.getByRole("button", { name: "Forward (Alt+Right)" });
    this.search = page.getByRole("button", { name: /Go to object, tree, string or GUID/ });
    this.theme = page.getByRole("button", { name: "Switch light and dark" });
  }

  /** The button that shows or hides a region. */
  toggle(region: "sidebar" | "bottom panel" | "inspector"): Locator {
    return this.page.getByRole("button", { name: new RegExp(`^Toggle ${region}`) });
  }

  /** Opens the palette with Ctrl+P, unless it is open already. */
  async ensureCommandPaletteOpen(): Promise<CommandPaletteModel> {
    const palette = new CommandPaletteModel(this.page);
    if (!(await palette.locator.isVisible())) await this.page.keyboard.press("Control+p");
    await palette.locator.waitFor();
    return palette;
  }

  /** Opens the palette from the title bar's search button. */
  async openCommandPalette(): Promise<CommandPaletteModel> {
    await this.search.click();
    const palette = new CommandPaletteModel(this.page);
    await palette.locator.waitFor();
    return palette;
  }
}
