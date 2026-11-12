// The tests' fixtures: every page talks to the mocked daemon, `visit` opens a route with the session token, and the
// page object models (e2e/pom/) for the shell and the views come ready made.
import { test as base } from "@playwright/test";
import { href, type Route } from "../src/route";
import { mockDaemon } from "./mock";
import { BottomPanelModel } from "./pom/BottomPanelModel";
import { CatalogModel } from "./pom/CatalogModel";
import { ConflictsModel } from "./pom/ConflictsModel";
import { DiffModel } from "./pom/DiffModel";
import { DocsModel } from "./pom/DocsModel";
import { EditorsModel } from "./pom/EditorsModel";
import { GameModsModel } from "./pom/GameModsModel";
import { HomeModel } from "./pom/HomeModel";
import { InspectorModel } from "./pom/InspectorModel";
import { LocationModel } from "./pom/LocationModel";
import { LuaModel } from "./pom/LuaModel";
import { ModDetailModel } from "./pom/ModDetailModel";
import { ModListModel } from "./pom/ModListModel";
import { PackageModel } from "./pom/PackageModel";
import { PatternsModel } from "./pom/PatternsModel";
import { ResourcePageModel } from "./pom/ResourcePageModel";
import { SidebarModel } from "./pom/SidebarModel";
import { StatusBarModel } from "./pom/StatusBarModel";
import { TitleBarModel } from "./pom/TitleBarModel";
import { ViewerModel } from "./pom/ViewerModel";

type Fixtures = {
  visit: (route: Route) => Promise<void>;
  titleBar: TitleBarModel;
  sidebar: SidebarModel;
  editors: EditorsModel;
  inspector: InspectorModel;
  statusBar: StatusBarModel;
  bottomPanel: BottomPanelModel;
  location: LocationModel;
  catalog: CatalogModel;
  patterns: PatternsModel;
  packagePage: PackageModel;
  home: HomeModel;
  docs: DocsModel;
  resourcePage: ResourcePageModel;
  lua: LuaModel;
  diff: DiffModel;
  viewer: ViewerModel;
  modList: ModListModel;
  modDetail: ModDetailModel;
  conflicts: ConflictsModel;
  gameMods: GameModsModel;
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
  titleBar: async ({ page }, use) => use(new TitleBarModel(page)),
  sidebar: async ({ page }, use) => use(new SidebarModel(page)),
  editors: async ({ page }, use) => use(new EditorsModel(page)),
  inspector: async ({ page }, use) => use(new InspectorModel(page)),
  statusBar: async ({ page }, use) => use(new StatusBarModel(page)),
  bottomPanel: async ({ page }, use) => use(new BottomPanelModel(page)),
  location: async ({ page }, use) => use(new LocationModel(page)),
  catalog: async ({ editors, inspector }, use) => use(new CatalogModel(editors, inspector)),
  patterns: async ({ editors, inspector }, use) => use(new PatternsModel(editors, inspector)),
  packagePage: async ({ editors }, use) => use(new PackageModel(editors)),
  home: async ({ editors }, use) => use(new HomeModel(editors)),
  docs: async ({ editors }, use) => use(new DocsModel(editors)),
  resourcePage: async ({ editors }, use) => use(new ResourcePageModel(editors)),
  lua: async ({ editors }, use) => use(new LuaModel(editors)),
  diff: async ({ editors }, use) => use(new DiffModel(editors)),
  viewer: async ({ editors }, use) => use(new ViewerModel(editors)),
  modList: async ({ editors }, use) => use(new ModListModel(editors)),
  modDetail: async ({ editors }, use) => use(new ModDetailModel(editors)),
  conflicts: async ({ editors }, use) => use(new ConflictsModel(editors)),
  gameMods: async ({ editors }, use) => use(new GameModsModel(editors)),
});

export { expect } from "@playwright/test";
