// The tests' fixtures: every page talks to the mocked daemon, `visit` opens a route with the session token, and the
// page object models (e2e/pom/) for the shell and the views come ready made.
import { test as base } from "@playwright/test";
import { href, type Route } from "../src/route";
import { mockDaemon } from "./mock";
import { BottomPanelModel } from "./pom/BottomPanelModel";
import { CatalogModel } from "./pom/CatalogModel";
import { EditorsModel } from "./pom/EditorsModel";
import { InspectorModel } from "./pom/InspectorModel";
import { LocationModel } from "./pom/LocationModel";
import { PackageModel } from "./pom/PackageModel";
import { PatternsModel } from "./pom/PatternsModel";
import { SidebarModel } from "./pom/SidebarModel";
import { StatusBarModel } from "./pom/StatusBarModel";

type Fixtures = {
  visit: (route: Route) => Promise<void>;
  sidebar: SidebarModel;
  editors: EditorsModel;
  inspector: InspectorModel;
  statusBar: StatusBarModel;
  bottomPanel: BottomPanelModel;
  location: LocationModel;
  catalog: CatalogModel;
  patterns: PatternsModel;
  packagePage: PackageModel;
};

export const test = base.extend<Fixtures>({
  page: async ({ page }, use) => {
    await mockDaemon(page);
    await use(page);
  },
  visit: async ({ page }, use) => {
    await use(async (route) => {
      await page.goto(`${href(route)}#token=test`);
    });
  },
  sidebar: async ({ page }, use) => use(new SidebarModel(page)),
  editors: async ({ page }, use) => use(new EditorsModel(page)),
  inspector: async ({ page }, use) => use(new InspectorModel(page)),
  statusBar: async ({ page }, use) => use(new StatusBarModel(page)),
  bottomPanel: async ({ page }, use) => use(new BottomPanelModel(page)),
  location: async ({ page }, use) => use(new LocationModel(page)),
  catalog: async ({ editors, inspector }, use) => use(new CatalogModel(editors, inspector)),
  patterns: async ({ editors, inspector }, use) => use(new PatternsModel(editors, inspector)),
  packagePage: async ({ editors }, use) => use(new PackageModel(editors)),
});

export { expect } from "@playwright/test";
