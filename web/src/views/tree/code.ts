// A source's text as lines of tokens, and the nodes each line holds. The daemon's printers say what every range
// is and names, so the view renders tokens rather than parsing the text.
import type { NodeSpans } from "../../api/NodeSpans";
import type { TextRange } from "../../api/TextRange";
import type { Token } from "../../api/Token";

/** A run of a line: a token's text with its kind and target, or plain text between tokens. */
export type Segment = { text: string; kind: string | null; target: string | null };

/** The lines a range touches; an end at column 0 of a later line leaves that line out. */
function linesOf({ start, end }: TextRange): number[] {
  const last = end.column === 0 && end.line > start.line ? end.line - 1 : end.line;
  return Array.from({ length: last - start.line + 1 }, (_, i) => start.line + i);
}

/** The lines of `text`, each cut at its tokens' edges. A token across lines is cut at each line's end. */
export function codeLines(text: string, tokens: Token[]): Segment[][] {
  const lines = text.split("\n");
  if (lines.length > 1 && lines.at(-1) === "") lines.pop();
  const byLine = new Map<number, Token[]>();
  for (const t of tokens) for (const l of linesOf(t.range)) byLine.set(l, [...(byLine.get(l) ?? []), t]);
  return lines.map((line, l) => {
    const out: Segment[] = [];
    let at = 0;
    for (const t of byLine.get(l) ?? []) {
      const from = Math.max(at, t.range.start.line < l ? 0 : t.range.start.column);
      const to = Math.min(line.length, t.range.end.line > l ? line.length : t.range.end.column);
      if (to <= from) continue;
      if (from > at) out.push({ text: line.slice(at, from), kind: null, target: null });
      out.push({ text: line.slice(from, to), kind: t.kind, target: t.target });
      at = to;
    }
    if (at < line.length || out.length === 0) out.push({ text: line.slice(at), kind: null, target: null });
    return out;
  });
}

/** The nodes whose code is on each line. */
export function lineNodes(map: NodeSpans[]): Map<number, number[]> {
  const out = new Map<number, number[]>();
  for (const { node, ranges } of map)
    for (const r of ranges)
      for (const l of linesOf(r)) {
        const nodes = out.get(l) ?? [];
        if (!nodes.includes(node)) out.set(l, [...nodes, node]);
      }
  return out;
}

/** The key a token's target opens: a tree (with its owner, if any), or the constant table of a `BCON/…#entry`.
 *  Slots, labels and anchors name places in this tree, and fields and primitives have no page yet. */
export function opens(target: string): string | null {
  if (/^plumb:tree\/[^#]+$/.test(target)) return target;
  const bcon = /^(plumb:BCON\/[^#]+)#/.exec(target);
  return bcon ? bcon[1] : null;
}

/** The node a label (`#'n13`) or anchor (`#n13`) target names. */
export function nodeOf(target: string): number | null {
  const m = /#'?n(\d+)$/.exec(target);
  return m ? Number(m[1]) : null;
}

/** What a target is highlighted as: a label and its anchor are the same place. */
export const highlightKey = (target: string) => target.replace("#'n", "#n");

/** Whether a target is a tree, for a peek at it on hover. */
export const isTree = (target: string) => /^plumb:tree\/[^#]+$/.test(target);
