// One side of a diff: a resource's text, of the copy in use or of one copy by content hash. A tree reads as code in
// a syntax, with tokens and its node map; any other resource as its text form.
import { useMemo } from "react";
import { entityKind } from "../../lib/keys";
import type { Syntax } from "../../api/Syntax";
import { useRead, useSource } from "../../lib/queries";
import type { Route } from "../../route";
import { codeLines, lineNodes, type Segment } from "../tree/code";

/** A resource and the copy of it to read; no copy is the one in use. */
export type DiffSide = { key: string; copy: string | null };

export type SideText = {
  /** The lines as plain text, which the diff compares. */
  text: string[];
  /** The lines as tokens, for colour. */
  lines: Segment[][];
  /** The nodes on each line, for a tree. */
  nodes: Map<number, number[]>;
  /** The resource has no text form, so `text` is empty whatever the copy holds: compare its bytes instead. */
  raw: boolean;
};

/** `key@hash`, or the key alone for the copy in use: how a side is written in a URL. */
export const sideParam = ({ key, copy }: DiffSide) => (copy ? `${key}@${copy}` : key);

/** A comparison of two copies of `key` by content hash, the older on the left; none unless both are known. */
export const compareRoute = (key: string, older?: string | null, newer?: string | null): Route | null =>
  older && newer ? { view: "diff", a: sideParam({ key, copy: older }), b: sideParam({ key, copy: newer }) } : null;

export function parseSide(param: string): DiffSide {
  const at = param.lastIndexOf("@");
  return at > 0 ? { key: param.slice(0, at), copy: param.slice(at + 1) } : { key: param, copy: null };
}

/** A side's text, or why it couldn't be read, or neither while it loads. */
export function useSideText(
  side: DiffSide | null,
  syntax: Syntax,
  owner: string | null,
): { data?: SideText; error: Error | null } {
  const tree = side ? entityKind(side.key) === "tree" : false;
  const source = useSource(side?.key ?? "", syntax, owner, !!side && tree, side?.copy ?? null);
  const read = useRead(side?.key ?? "", side?.copy ?? null, !!side && !tree);
  const text = tree ? source.data?.text : read.data ? (read.data.text ?? read.data.note ?? "") : undefined;
  const tokens = tree ? source.data?.tokens : undefined;
  const map = tree ? source.data?.map : undefined;
  const raw = !tree && read.data?.form === "raw" && read.data.text == null && read.data.note == null;
  const data = useMemo(
    () =>
      text === undefined
        ? undefined
        : {
            text: text.replace(/\n$/, "").split("\n"),
            lines: codeLines(text, tokens ?? []),
            nodes: lineNodes(map ?? []),
            raw,
          },
    [text, tokens, map, raw],
  );
  return { data, error: (tree ? source.error : read.error) ?? null };
}

/** The span of `a` and `b` that differs, after their common start and end, as [from, toA, toB). */
export function changedSpan(a: string, b: string): [number, number, number] {
  let from = 0;
  while (from < a.length && from < b.length && a[from] === b[from]) from++;
  let endA = a.length;
  let endB = b.length;
  while (endA > from && endB > from && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  return [from, endA, endB];
}

/** A line's runs cut at [from, to), the runs inside marked as changed. */
export function markRange(segs: Segment[], from: number, to: number): (Segment & { changed: boolean })[] {
  const out: (Segment & { changed: boolean })[] = [];
  let at = 0;
  for (const s of segs) {
    const end = at + s.text.length;
    const cuts = [at, Math.min(Math.max(from, at), end), Math.min(Math.max(to, at), end), end];
    for (let k = 0; k < 3; k++)
      if (cuts[k + 1] > cuts[k])
        out.push({ ...s, text: s.text.slice(cuts[k] - at, cuts[k + 1] - at), changed: k === 1 });
    at = end;
  }
  return out;
}
