// Routes: what an editor tab shows. The URL names the focused tab's route: `/`, `/catalog?path=…`,
// `/package?path=…&tab=…`, `/pack?code=…&tab=…`, `/lua?at=…`, `/viewer?key=plumb:…` or `/resource?key=plumb:…`, with `&part=…` for a view of an object or tree other
// than its first. Tabs and back and forward live in the editor store (lib/editors.ts).

export type Route =
  | { view: "home" }
  /** The documentation: its index, or a reference page (its path under docs/, such as `formats/bhav`), at a
   *  heading's anchor. */
  | { view: "docs"; page?: string; at?: string }
  /** The objects under a catalog category; the empty path lists every object. */
  | { view: "catalog"; path: string }
  /** A package: for a mod, its source page. `tab` picks a view other than the overview. */
  | { view: "package"; path: string; tab?: PackageTab }
  /** A Maxis pack's source page, by its code (`Base`, `EP4`, …). */
  | { view: "pack"; code: string; tab?: PackTab }
  /** The game's Lua API, at an owner (`globals` or a namespace or class name) or a function (its `plumb:lua/` id). */
  | { view: "lua"; at?: string }
  /** The installed mods in load order, or where they collide, with one group open: the key of the first resource in
   *  it. `folder` lists the packages in one Downloads folder (`.` for those outside any); `only: "game"` lists the game
   *  folder's mods alone. A mod itself is its package's page. */
  | { view: "mods"; show?: "conflicts"; group?: string; folder?: string; only?: "game" }
  /** Two resources compared side by side, each `key` or `key@hash` for one copy of it. */
  | { view: "diff"; a: string; b: string }
  /** An object in 3D: `key` is the object's key URI, as for its page. */
  | { view: "viewer"; key: string }
  /** `part` picks a view of an object or tree page; without it, the first. A tree's key can carry the object it
   *  runs for, `?owner=<group>`. `copy` shows a tree's copy with that content hash rather than the one in use. */
  | { view: "resource"; key: string; part?: Part; copy?: string };

/** The views of a package page besides its overview; conflicts only for a mod. */
export const PACKAGE_TABS = ["resources", "conflicts"] as const;
export type PackageTab = (typeof PACKAGE_TABS)[number];

/** The views of a pack page besides its overview. */
export const PACK_TABS = ["files"] as const;
export type PackTab = (typeof PACK_TABS)[number];

const isPackageTab = (value: unknown): value is PackageTab => PACKAGE_TABS.includes(value as PackageTab);
const isPackTab = (value: unknown): value is PackTab => PACK_TABS.includes(value as PackTab);

/** The views of an object page besides its overview. */
export const OBJECT_PARTS = ["interactions", "code", "tuning", "strings", "files"] as const;
export type ObjectPart = (typeof OBJECT_PARTS)[number];

/** The views of a tree page besides its Sima. */
export const TREE_PARTS = ["assembly", "graph", "calls", "overrides"] as const;
export type TreePart = (typeof TREE_PARTS)[number];

/** The views of any other resource's page besides its contents. */
export const RESOURCE_PARTS = ["copies", "compare"] as const;
export type ResourcePart = (typeof RESOURCE_PARTS)[number];

export type Part = ObjectPart | TreePart | ResourcePart;
export const PARTS: readonly Part[] = [...OBJECT_PARTS, ...TREE_PARTS, ...RESOURCE_PARTS];

export const isPart = (value: unknown): value is Part => PARTS.includes(value as Part);
export const isObjectPart = (value: unknown): value is ObjectPart => OBJECT_PARTS.includes(value as ObjectPart);
export const isTreePart = (value: unknown): value is TreePart => TREE_PARTS.includes(value as TreePart);
export const isResourcePart = (value: unknown): value is ResourcePart => RESOURCE_PARTS.includes(value as ResourcePart);

/** Whether a value read back from storage is a route. */
export function isRoute(value: unknown): value is Route {
  if (typeof value !== "object" || value === null || !("view" in value)) return false;
  const r = value as Record<string, unknown>;
  return (
    r.view === "home" ||
    (r.view === "docs" &&
      (r.page === undefined || typeof r.page === "string") &&
      (r.at === undefined || typeof r.at === "string")) ||
    (r.view === "catalog" && typeof r.path === "string") ||
    (r.view === "package" && typeof r.path === "string" && (r.tab === undefined || isPackageTab(r.tab))) ||
    (r.view === "pack" && typeof r.code === "string" && (r.tab === undefined || isPackTab(r.tab))) ||
    (r.view === "lua" && (r.at === undefined || typeof r.at === "string")) ||
    (r.view === "diff" && typeof r.a === "string" && typeof r.b === "string") ||
    (r.view === "mods" &&
      (r.group === undefined || typeof r.group === "string") &&
      (r.folder === undefined || typeof r.folder === "string") &&
      (r.only === undefined || r.only === "game") &&
      (r.show ?? "conflicts") === "conflicts") ||
    (r.view === "viewer" && typeof r.key === "string") ||
    (r.view === "resource" &&
      typeof r.key === "string" &&
      (r.part === undefined || isPart(r.part)) &&
      (r.copy === undefined || typeof r.copy === "string"))
  );
}

export function parse(pathname: string, search: string): Route {
  const q = new URLSearchParams(search);
  const path = q.get("path");
  const key = q.get("key");
  if (pathname === "/docs") {
    const page = q.get("page");
    if (!page) return { view: "docs" };
    return q.get("at") ? { view: "docs", page, at: q.get("at")! } : { view: "docs", page };
  }
  if (pathname === "/catalog") return { view: "catalog", path: path ?? "" };
  if (pathname === "/package" && path) {
    const tab = q.get("tab");
    return isPackageTab(tab) ? { view: "package", path, tab } : { view: "package", path };
  }
  if (pathname === "/pack" && q.get("code")) {
    const tab = q.get("tab");
    const code = q.get("code")!;
    return isPackTab(tab) ? { view: "pack", code, tab } : { view: "pack", code };
  }
  if (pathname === "/diff" && q.get("a") && q.get("b")) return { view: "diff", a: q.get("a")!, b: q.get("b")! };
  if (pathname === "/mods") {
    if (q.get("folder")) return { view: "mods", folder: q.get("folder")! };
    if (q.get("only") === "game") return { view: "mods", only: "game" };
    if (q.get("show") !== "conflicts") return { view: "mods" };
    return q.get("group")
      ? { view: "mods", show: "conflicts", group: q.get("group")! }
      : { view: "mods", show: "conflicts" };
  }
  if (pathname === "/lua") return q.get("at") ? { view: "lua", at: q.get("at")! } : { view: "lua" };
  if (pathname === "/viewer" && key) return { view: "viewer", key };
  if (pathname === "/resource" && key) {
    const part = q.get("part");
    const copy = q.get("copy");
    return { view: "resource", key, ...(isPart(part) ? { part } : {}), ...(copy ? { copy } : {}) };
  }
  return { view: "home" };
}

export function href(route: Route): string {
  switch (route.view) {
    case "home":
      return "/";
    case "docs":
      if (!route.page) return "/docs";
      return `/docs?${new URLSearchParams(route.at ? { page: route.page, at: route.at } : { page: route.page })}`;
    case "catalog":
      return route.path ? `/catalog?${new URLSearchParams({ path: route.path })}` : "/catalog";
    case "package":
      return `/package?${new URLSearchParams(route.tab ? { path: route.path, tab: route.tab } : { path: route.path })}`;
    case "pack":
      return `/pack?${new URLSearchParams(route.tab ? { code: route.code, tab: route.tab } : { code: route.code })}`;
    case "diff":
      return `/diff?${new URLSearchParams({ a: route.a, b: route.b })}`;
    case "mods":
      if (route.folder) return `/mods?${new URLSearchParams({ folder: route.folder })}`;
      if (route.only) return `/mods?only=${route.only}`;
      if (route.show && route.group) return `/mods?${new URLSearchParams({ show: route.show, group: route.group })}`;
      return route.show ? `/mods?show=${route.show}` : "/mods";
    case "lua":
      return route.at ? `/lua?${new URLSearchParams({ at: route.at })}` : "/lua";
    case "viewer":
      return `/viewer?${new URLSearchParams({ key: route.key })}`;
    case "resource":
      return `/resource?${new URLSearchParams({
        key: route.key,
        ...(route.part ? { part: route.part } : {}),
        ...(route.copy ? { copy: route.copy } : {}),
      })}`;
  }
}

/** Whether two routes belong in the same tab: the views of one object share it, and the documentation, the Lua API
 *  and the mods are a tab each. */
export function sameTab(a: Route, b: Route): boolean {
  if (a.view === "resource" && b.view === "resource") return a.key === b.key;
  if (a.view === "lua" && b.view === "lua") return true;
  if (a.view === "docs" && b.view === "docs") return true;
  if (a.view === "mods" && b.view === "mods") return true;
  if (a.view === "package" && b.view === "package") return a.path === b.path;
  if (a.view === "pack" && b.view === "pack") return a.code === b.code;
  return href(a) === href(b);
}

export type OpenOptions = {
  /** Open in a new tab rather than the preview tab. */
  newTab?: boolean;
  /** Open in a new tab in the editor group beside the focused one, splitting it if there is none. */
  side?: boolean;
};

let opener: ((route: Route, options?: OpenOptions) => void) | undefined;

/** Called once by the editor store, which owns the tabs. */
export function setOpener(open: (route: Route, options?: OpenOptions) => void) {
  opener = open;
}

/** Opens a route in the focused editor group. */
export function navigate(route: Route, options?: OpenOptions) {
  opener?.(route, options);
}
