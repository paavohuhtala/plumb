// The documentation tab: the index of references with a search over their titles and headings, or one reference
// rendered from the repo's Markdown, scrolled to a heading. Links between references stay in the tab.
import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { navigate, parse, type Route } from "../../route";
import { Label } from "../../ui/Label";
import { LinkButton } from "../../ui/LinkButton";
import { LocationBar, type Crumb } from "../../ui/LocationBar";
import { Note, QueryState } from "../../ui/Note";
import { Places } from "../../ui/Places";
import { SearchField } from "../../ui/SearchField";
import { DOCS, searchDocs, useDocs } from "./docs";
import styles from "./DocsPage.module.css";

const INDEX: Crumb = { name: "Documentation", onClick: () => navigate({ view: "docs" }) };

/** Opens a page's link to another reference, or to a heading, in this tab. Enter on a link clicks it too. */
function followLink(e: MouseEvent) {
  const link = (e.target as HTMLElement).closest<HTMLAnchorElement>("a[data-route]");
  if (!link) return;
  e.preventDefault();
  const url = new URL(link.href);
  navigate(parse(url.pathname, url.search));
}

function Index() {
  const docs = useDocs();
  const [text, setText] = useState("");
  const pages = useMemo(() => docs.data?.PAGES ?? [], [docs.data]);
  const hits = useMemo(() => searchDocs(pages, text), [pages, text]);
  const lua = text.trim() && "lua api".includes(text.trim().toLowerCase());
  return (
    <div className={styles.page}>
      <h2>Documentation</h2>
      <SearchField className={styles.filter} label="Search titles and headings" value={text} onChange={setText} />
      <QueryState query={docs} />
      {text.trim() ? (
        <ul className={styles.hits} aria-label="Results">
          {lua && (
            <li>
              <LinkButton onClick={() => navigate({ view: "lua" })}>Lua API</LinkButton>
            </li>
          )}
          {hits.map((h) => (
            <li key={`${h.page.id}#${h.anchor ?? ""}`}>
              <LinkButton onClick={() => navigate({ view: "docs", page: h.page.id, at: h.anchor })}>
                {h.text}
              </LinkButton>
              {h.anchor && <span className={styles.dim}>{h.page.title}</span>}
            </li>
          ))}
          {!lua && hits.length === 0 && docs.data && <Note>Nothing matches.</Note>}
        </ul>
      ) : (
        <>
          <Places places={DOCS.filter((d) => d.name !== "Formats")} />
          <section className={styles.sect} aria-label="Formats">
            <Label as="h3">Formats</Label>
            <ul className={styles.formats}>
              {pages
                .filter((p) => p.id.startsWith("formats/"))
                .map((p) => {
                  const [name, about] = p.title.split(" — ");
                  return (
                    <li key={p.id}>
                      <LinkButton onClick={() => navigate({ view: "docs", page: p.id })}>{name}</LinkButton>
                      {about && <span className={styles.dim}>{about}</span>}
                    </li>
                  );
                })}
            </ul>
          </section>
        </>
      )}
    </div>
  );
}

function Article({ page, at }: { page: string; at?: string }) {
  const docs = useDocs();
  const body = useRef<HTMLDivElement>(null);
  const found = docs.data?.PAGES.find((p) => p.id === page);
  const html = useMemo(
    () => (found && docs.data ? docs.data.renderPage(found, new Set(docs.data.PAGES.map((p) => p.id))) : ""),
    [found, docs.data],
  );
  useEffect(() => {
    const scroller = body.current?.parentElement;
    if (!scroller || !html) return;
    const target = at ? body.current?.querySelector(`[data-anchor="${CSS.escape(at)}"]`) : null;
    if (target) target.scrollIntoView({ block: "start" });
    else scroller.scrollTop = 0;
  }, [html, at]);
  if (docs.data && !found) return <Note className={styles.note}>No page {page}</Note>;
  return (
    <>
      <QueryState query={docs} className={styles.note} />
      {html && (
        // The HTML is the repo's own references, bundled at build time. The click handler only routes the links in
        // it, which are links to begin with.
        // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions
        <div ref={body} className={styles.prose} onClick={followLink} dangerouslySetInnerHTML={{ __html: html }} />
      )}
    </>
  );
}

export function DocsPage({ route }: { route: Extract<Route, { view: "docs" }> }) {
  const docs = useDocs();
  const title = docs.data?.PAGES.find((p) => p.id === route.page)?.title ?? route.page ?? "";
  return (
    <div className={styles.view}>
      <LocationBar crumbs={route.page ? [INDEX, { name: title }] : [{ name: "Documentation" }]} />
      <div className={styles.scroller}>{route.page ? <Article page={route.page} at={route.at} /> : <Index />}</div>
    </div>
  );
}
