import type { Locator } from "@playwright/test";
import { CodePaneModel } from "./CodePaneModel";
import type { EditorsModel } from "./EditorsModel";
import { GraphModel } from "./GraphModel";
import { GridModel } from "./GridModel";
import { ReadForMenuModel } from "./ReadForMenuModel";

/** A resource's page in the editor area: an object, a tree or any other resource. Its views (Overview, Interactions,
 *  Sima, Assembly, Graph, Calls, …) are buttons in the location bar; each view's parts are regions. */
export class ResourcePageModel {
  readonly locator: Locator;
  /** The contents of a resource that isn't an object or a tree. */
  readonly contents: Locator;
  readonly sima: CodePaneModel;
  readonly assembly: CodePaneModel;
  readonly graph: GraphModel;
  /** The call graph of Calls. */
  readonly callGraph: Locator;
  readonly callers: Locator;
  readonly callees: Locator;
  /** An object's pie menu entries. */
  readonly interactions: GridModel;
  /** The objects a shared tree is read for. */
  readonly readFor: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.contents = this.locator.getByRole("region", { name: "Contents" });
    this.sima = new CodePaneModel("Sima", this.locator);
    this.assembly = new CodePaneModel("Assembly", this.locator);
    this.graph = new GraphModel(this.locator);
    this.callGraph = this.locator.getByRole("region", { name: "Call graph" });
    this.callers = this.locator.getByRole("list", { name: "Callers" });
    this.callees = this.locator.getByRole("list", { name: "Callees" });
    this.interactions = new GridModel("Interactions", this.locator);
    this.readFor = this.locator.getByRole("button", { name: /^Read for:/ });
  }

  /** A button in the page, such as a view or a toggle. */
  button(name: string | RegExp, exact?: boolean): Locator {
    return this.locator.getByRole("button", exact === undefined ? { name } : { name, exact });
  }

  /** Switches to one of the page's views. */
  async show(view: string): Promise<void> {
    await this.button(view, true).click();
  }

  /** The button in the Interactions grid that opens an interaction's tree, named by the tree. */
  interactionTree(name: string): Locator {
    return this.interactions.locator.getByRole("button", { name, exact: true });
  }

  region(name: string): Locator {
    return this.locator.getByRole("region", { name });
  }

  /** Opens the menu of objects a shared tree can be read for. */
  async openReadFor(): Promise<ReadForMenuModel> {
    await this.readFor.click();
    const menu = new ReadForMenuModel(this.locator.page());
    await menu.locator.waitFor();
    return menu;
  }
}
