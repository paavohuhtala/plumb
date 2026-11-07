// The documentation: references that hold for every install, as opposed to the pages about the user's own game.
// The Markdown pages and their renderer load on first use; the Lua API comes from the daemon.
import { useQuery } from "@tanstack/react-query";
import type { Place } from "../../ui/Places";
import type { DocPage } from "./markdown";

/** The bundled pages and the renderer, loaded once. */
export const useDocs = (enabled = true) =>
  useQuery({ queryKey: ["docs"], queryFn: () => import("./pages"), staleTime: Infinity, gcTime: Infinity, enabled });

/** Where the home page leads into the documentation. */
export const DOCS: Place[] = [
  {
    route: { view: "docs", page: "sima-reference" },
    icon: "code",
    name: "Sima reference",
    summary: "The language trees are written in, and the nodes each construct becomes",
  },
  {
    route: { view: "docs", page: "mod-conflicts" },
    icon: "alert",
    name: "Mod conflicts",
    summary: "Load order, conflicts and duplicates, patches, and how to resolve them",
  },
  {
    route: { view: "docs" },
    icon: "file",
    name: "Formats",
    summary: "How packages and the resources in them are laid out",
  },
  {
    route: { view: "lua" },
    icon: "cmd",
    name: "Lua API",
    summary: "The functions, classes and constants the game gives Lua scripts",
  },
];

/** A page or heading a search found. */
export type DocHit = { page: DocPage; anchor?: string; text: string };

/** Pages whose title contains `text`, then headings that do, ignoring case. */
export function searchDocs(pages: readonly DocPage[], text: string): DocHit[] {
  const q = text.trim().toLowerCase();
  if (!q) return [];
  const titles = pages.filter((p) => p.title.toLowerCase().includes(q)).map((page) => ({ page, text: page.title }));
  const headings = pages.flatMap((page) =>
    page.headings
      .filter((h) => h.depth > 1 && h.text.toLowerCase().includes(q))
      .map((h) => ({ page, anchor: h.anchor, text: h.text })),
  );
  return [...titles, ...headings];
}
