// The repo's Markdown references as pages: titles, headings with GitHub's anchors, and HTML whose links between
// references open them in the IDE. Links into the rest of the repo, which the IDE doesn't show, become plain text.
import { Marked, Renderer, type Token, type Tokens } from "marked";
import { href } from "../../route";

export type Heading = { anchor: string; text: string; depth: number };

export type DocPage = {
  /** The path under docs/ without `.md`: `sima-reference`, `formats/bhav`. */
  id: string;
  title: string;
  headings: Heading[];
  source: string;
};

const ENTITIES: Record<string, string> = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#39;": "'" };

/** Inline tokens as the text they show, without markup. */
function inlineText(tokens: Token[]): string {
  return tokens
    .map((t) => {
      if ("tokens" in t && t.tokens) return inlineText(t.tokens);
      if (t.type === "br") return " ";
      if (t.type === "html") return "";
      return "text" in t ? String(t.text).replace(/&(amp|lt|gt|quot|#39);/g, (e) => ENTITIES[e]) : "";
    })
    .join("");
}

/** GitHub's anchor for a heading: lower case, punctuation dropped, spaces as hyphens. */
export const slug = (text: string) =>
  text
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .replace(/\s/g, "-");

/** Anchors for headings in order, numbering repeats as GitHub does: `flags`, `flags-1`. */
export function anchors(texts: string[]): string[] {
  const seen = new Map<string, number>();
  return texts.map((t) => {
    const base = slug(t);
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return n ? `${base}-${n}` : base;
  });
}

/** A page's title and headings from its Markdown. */
export function readPage(id: string, source: string): DocPage {
  const tokens = new Marked().lexer(source);
  const heads = tokens.filter((t): t is Tokens.Heading => t.type === "heading");
  const texts = heads.map((h) => inlineText(h.tokens));
  const ids = anchors(texts);
  const title = heads.find((h) => h.depth === 1);
  return {
    id,
    title: title ? inlineText(title.tokens) : id,
    headings: heads.map((h, i) => ({ anchor: ids[i], text: texts[i], depth: h.depth })),
    source,
  };
}

/** Where a link in page `from` goes: a docs route's URL, an outside URL as it is, or null for a part of the repo the
 *  IDE doesn't show. */
export function resolveLink(from: string, link: string, pages: ReadonlySet<string>): string | null {
  if (/^[a-z]+:/i.test(link)) return link;
  const [path, fragment] = link.split("#") as [string, string | undefined];
  if (!path) return href({ view: "docs", page: from, ...(fragment ? { at: fragment } : {}) });
  const parts = from.split("/").slice(0, -1);
  for (const seg of path.split("/")) {
    if (seg === "..") parts.pop();
    else if (seg !== ".") parts.push(seg);
  }
  const target = parts.join("/").replace(/\.md$/, "");
  if (!path.endsWith(".md") || !pages.has(target)) return null;
  return href({ view: "docs", page: target, ...(fragment ? { at: fragment } : {}) });
}

const escape = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** A page as HTML: headings carry their anchor in `data-anchor` and a link to themselves, and links resolve as
 *  `resolveLink` says, those to docs routes marked `data-route`. */
export function renderPage(page: DocPage, pages: ReadonlySet<string>): string {
  const renderer = new Renderer();
  let heading = 0;
  renderer.heading = function ({ tokens, depth }: Tokens.Heading) {
    const anchor = page.headings[heading++]?.anchor ?? "";
    const self = escape(href({ view: "docs", page: page.id, at: anchor }));
    const text = this.parser.parseInline(tokens);
    if (depth === 1) return `<h1 data-anchor="${anchor}">${text}</h1>\n`;
    return `<h${depth} data-anchor="${anchor}">${text}<a class="anchor" href="${self}" data-route aria-label="Link to this section">#</a></h${depth}>\n`;
  };
  renderer.link = function ({ href: link, title, tokens }: Tokens.Link) {
    const text = this.parser.parseInline(tokens);
    const to = resolveLink(page.id, link, pages);
    const t = title ? ` title="${escape(title)}"` : "";
    if (to === null) return `<span>${text}</span>`;
    if (to.startsWith("/docs")) return `<a href="${escape(to)}" data-route${t}>${text}</a>`;
    return `<a href="${escape(to)}" target="_blank" rel="noreferrer"${t}>${text}</a>`;
  };
  renderer.code = ({ text, lang }: Tokens.Code) =>
    `<pre data-lang="${escape(lang ?? "")}"><code>${escape(text)}</code></pre>\n`;
  return new Marked({ renderer, gfm: true }).parse(page.source, { async: false });
}
