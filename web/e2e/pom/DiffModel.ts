import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";

/** Two copies compared, in a diff tab or a resource's Compare view: the Differences region, as text or, for a
 *  binary resource, a hex dump of the bytes that differ. */
export class DiffModel {
  readonly locator: Locator;
  readonly differences: Locator;
  /** A resource's Compare view, with its version picker. */
  readonly compare: Locator;
  readonly olderVersion: Locator;
  /** The hex dump of the bytes that differ, both sides side by side. */
  readonly bytes: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.differences = this.locator.getByRole("region", { name: "Differences" });
    this.compare = this.locator.getByRole("region", { name: "Compare versions" });
    this.olderVersion = this.locator.getByRole("combobox", { name: "Older version" });
    this.bytes = this.differences.getByRole("table", { name: "Bytes that differ" });
  }
}
