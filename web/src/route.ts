// Routes: what an editor tab shows. The URL names the focused tab's route: `/`, `/catalog?path=…`,
// `/package?path=…` or `/resource?key=plumb:…`. Tabs and back and forward live in the editor store (lib/editors.ts).

export type Route =
  | { view: "home" }
  /** The objects under a catalog category; the empty path lists every object. */
  | { view: "catalog"; path: string }
  | { view: "package"; path: string }
  | { view: "resource"; key: string };

export function parse(pathname: string, search: string): Route {
  const q = new URLSearchParams(search);
  const path = q.get("path");
  const key = q.get("key");
  if (pathname === "/catalog") return { view: "catalog", path: path ?? "" };
  if (pathname === "/package" && path) return { view: "package", path };
  if (pathname === "/resource" && key) return { view: "resource", key };
  return { view: "home" };
}

export function href(route: Route): string {
  switch (route.view) {
    case "home":
      return "/";
    case "catalog":
      return route.path ? `/catalog?${new URLSearchParams({ path: route.path })}` : "/catalog";
    case "package":
      return `/package?${new URLSearchParams({ path: route.path })}`;
    case "resource":
      return `/resource?${new URLSearchParams({ key: route.key })}`;
  }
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
