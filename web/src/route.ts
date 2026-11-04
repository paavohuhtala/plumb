// The URL is the address of what the editor shows: `/`, `/package?path=…` or `/resource?key=plumb:…`.
import { useSyncExternalStore } from "react";

export type Route = { view: "home" } | { view: "package"; path: string } | { view: "resource"; key: string };

function parse(): Route {
  const q = new URLSearchParams(location.search);
  const path = q.get("path");
  const key = q.get("key");
  if (location.pathname === "/package" && path) return { view: "package", path };
  if (location.pathname === "/resource" && key) return { view: "resource", key };
  return { view: "home" };
}

export function href(route: Route): string {
  switch (route.view) {
    case "home":
      return "/";
    case "package":
      return `/package?${new URLSearchParams({ path: route.path })}`;
    case "resource":
      return `/resource?${new URLSearchParams({ key: route.key })}`;
  }
}

const listeners = new Set<() => void>();
let current = parse();
let currentHref = location.pathname + location.search;

window.addEventListener("popstate", () => {
  currentHref = location.pathname + location.search;
  current = parse();
  listeners.forEach((l) => l());
});

export function navigate(route: Route) {
  const target = href(route);
  if (target === currentHref) return;
  history.pushState(null, "", target);
  currentHref = target;
  current = parse();
  listeners.forEach((l) => l());
}

export function useRoute(): Route {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );
}
