import type { Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";

/** The documentation in the editor area: the index with its sections and search, or a reference page. */
export class DocsModel {
  readonly locator: Locator;
  readonly search: Locator;
  readonly results: Locator;
  /** The page's title. */
  readonly title: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.search = this.locator.getByRole("searchbox", { name: "Search titles and headings" });
    this.results = this.locator.getByRole("list", { name: "Results" });
    this.title = this.locator.getByRole("heading", { level: 1 });
  }

  /** A section of the index, such as Formats. */
  section(name: string): Locator {
    return this.locator.getByRole("region", { name });
  }

  heading(name: string | RegExp, level: number): Locator {
    return this.locator.getByRole("heading", { name, level });
  }
}
