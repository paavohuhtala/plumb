import { expect, test } from "vitest";
import { parse } from "../../route";
import { anchors, readPage, renderPage, resolveLink, slug } from "./markdown";
import { PAGES } from "./pages";

test("anchors are GitHub's, repeats numbered", () => {
  expect(slug("Scope by instance range (BHAV, BCON, TPRP, TRCN)")).toBe("scope-by-instance-range-bhav-bcon-tprp-trcn");
  expect(slug("`OBJD` layout")).toBe("objd-layout");
  expect(anchors(["Flags", "Names", "Flags"])).toEqual(["flags", "names", "flags-1"]);
});

test("a page reads its title and headings as text", () => {
  const page = readPage("formats/x", "# The *X* format\n\nWhat `X` is.\nMore.\n\n## Layout\n\n## Layout\n");
  expect(page.title).toBe("The X format");
  expect(page.headings).toEqual([
    { anchor: "the-x-format", text: "The X format", depth: 1 },
    { anchor: "layout", text: "Layout", depth: 2 },
    { anchor: "layout-1", text: "Layout", depth: 2 },
  ]);
});

test("links between references open them; links into the rest of the repo don't", () => {
  const pages = new Set(["sima-reference", "formats/bhav", "formats/str"]);
  expect(resolveLink("formats/bhav", "str.md", pages)).toBe("/docs?page=formats%2Fstr");
  expect(resolveLink("formats/bhav", "#flags", pages)).toBe("/docs?page=formats%2Fbhav&at=flags");
  expect(resolveLink("sima-reference", "formats/bhav.md#nodes", pages)).toBe("/docs?page=formats%2Fbhav&at=nodes");
  expect(resolveLink("formats/bhav", "../sima-reference.md", pages)).toBe("/docs?page=sima-reference");
  expect(resolveLink("formats/bhav", "../research/r3-vm-runtime.md", pages)).toBeNull();
  expect(resolveLink("sima-reference", "sima-design.md#decompiler", pages)).toBeNull();
  expect(resolveLink("formats/bhav", "../../crates/plumb-core/src/lib.rs", pages)).toBeNull();
  expect(resolveLink("formats/bhav", "https://example.org/", pages)).toBe("https://example.org/");
});

test("headings carry their anchors and links to themselves; code is escaped", () => {
  const page = readPage(
    "formats/x",
    "# X\n\n## Flags\n\nSee [names](#names) and [notes](../research/n.md).\n\n```sima\nif a < b {}\n```\n",
  );
  const html = renderPage(page, new Set(["formats/x"]));
  expect(html).toContain('<h2 data-anchor="flags">Flags<a class="anchor" href="/docs?page=formats%2Fx&amp;at=flags"');
  expect(html).toContain('<a href="/docs?page=formats%2Fx&amp;at=names" data-route>names</a>');
  expect(html).toContain("<span>notes</span>");
  expect(html).toContain('<pre data-lang="sima"><code>if a &lt; b {}</code></pre>');
});

test("the bundled references are the Sima reference and the format specs, and their links land on headings", () => {
  expect(PAGES[0].id).toBe("sima-reference");
  expect(PAGES.some((p) => p.id === "formats/bhav")).toBe(true);
  expect(PAGES.some((p) => p.id.startsWith("research/"))).toBe(false);
  const ids = new Set(PAGES.map((p) => p.id));
  const broken: string[] = [];
  for (const page of PAGES) {
    for (const [, url] of renderPage(page, ids).matchAll(/href="(\/docs\?[^"]+)"/g)) {
      const u = new URL(url.replaceAll("&amp;", "&"), "http://x");
      const route = parse(u.pathname, u.search);
      if (route.view !== "docs" || !route.at) continue;
      const target = PAGES.find((p) => p.id === route.page);
      if (!target?.headings.some((h) => h.anchor === route.at)) broken.push(`${page.id} → ${route.page}#${route.at}`);
    }
  }
  expect(broken).toEqual([]);
});
