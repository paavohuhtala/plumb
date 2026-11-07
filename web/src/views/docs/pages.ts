// The references bundled into the IDE: the Sima reference, the guide to mod conflicts and the format specs from the
// repo's docs/. Working notes
// (docs/research, docs/local) and design documents stay out. This module and the Markdown renderer load on first
// use, through useDocs.
import { readPage, type DocPage } from "./markdown";

const SOURCES = import.meta.glob<string>(
  ["../../../../docs/sima-reference.md", "../../../../docs/mod-conflicts.md", "../../../../docs/formats/*.md"],
  { query: "?raw", import: "default", eager: true },
);

/** The pages: the Sima reference first, then the formats by title. */
export const PAGES: DocPage[] = Object.entries(SOURCES)
  .map(([path, source]) => readPage(path.replace(/^.*\/docs\//, "").replace(/\.md$/, ""), source))
  .toSorted(
    (a, b) => Number(b.id === "sima-reference") - Number(a.id === "sima-reference") || a.title.localeCompare(b.title),
  );

export { renderPage } from "./markdown";
