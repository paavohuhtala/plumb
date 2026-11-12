import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";

/** The Lua API in the editor area: a region per owner (Globals, a namespace or a class), each function a button. */
export class LuaModel {
  readonly locator: Locator;
  readonly filter: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.filter = this.locator.getByRole("searchbox", { name: "Filter functions" });
  }

  owner(name: string): Locator {
    return this.locator.getByRole("region", { name });
  }
}
