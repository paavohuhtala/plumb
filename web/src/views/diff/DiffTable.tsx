// Two texts side by side: removed lines on the left, added on the right, a changed pair with its changed span
// marked. Unchanged runs fold; a click on a line of a tree marks every line of its nodes on that side.
import { useMemo, useState } from "react";
import { KIND } from "../tree/CodeView";
import { num } from "../../lib/format";
import { diffLines, hunks, MAX_EDITS, type DiffRow } from "./lineDiff";
import { changedSpan, markRange, type SideText } from "./side";
import styles from "./Diff.module.css";
import { Note } from "../../ui/Note";

type Side = "left" | "right";

function Code({ text, from, to }: { text: SideText["lines"][number] | undefined; from: number; to: number }) {
  if (!text) return null;
  return (
    <>
      {markRange(text, from, to).map((s, i, all) => {
        // A run is where it starts in its line.
        const at = all.slice(0, i).reduce((n, x) => n + x.text.length, 0);
        const kind = s.kind ? KIND[s.kind] : undefined;
        const className = [kind, s.changed && styles.changed].filter(Boolean).join(" ");
        return className ? (
          <span key={at} className={className}>
            {s.text}
          </span>
        ) : (
          s.text
        );
      })}
    </>
  );
}

/** The diff of `left` against `right`; `tag` names what is compared, so unfolded runs reset when it changes. */
export function DiffTable({
  left,
  right,
  tag,
  same = "No differences.",
}: {
  left: SideText;
  right: SideText;
  tag: string;
  /** What to say when the texts are the same. */
  same?: string;
}) {
  const rows = useMemo(() => diffLines(left.text, right.text), [left.text, right.text]);
  const folded = useMemo(() => (rows ? hunks(rows) : []), [rows]);
  const [open, setOpen] = useState(new Set<string>());
  const [mark, setMark] = useState<{ side: Side; nodes: number[] } | null>(null);
  if (!rows)
    return (
      <Note className={styles.note}>Too large to compare: the texts differ in more than {num(MAX_EDITS)} lines.</Note>
    );
  if (!rows.some((r) => r.kind !== "same")) return <Note className={styles.note}>{same}</Note>;

  const sideOf = (side: Side) => (side === "left" ? left : right);
  const marked = (side: Side, line: number | null) =>
    !!mark &&
    mark.side === side &&
    line !== null &&
    !!sideOf(side)
      .nodes.get(line)
      ?.some((n) => mark.nodes.includes(n));
  const pick = (side: Side, line: number | null) => {
    const nodes = line === null ? undefined : sideOf(side).nodes.get(line);
    setMark(nodes ? { side, nodes } : null);
  };
  const cell = (side: Side, r: DiffRow) => {
    const line = side === "left" ? r.left : r.right;
    const span =
      r.kind === "change" && r.left !== null && r.right !== null
        ? changedSpan(left.text[r.left], right.text[r.right])
        : null;
    const [from, to] = span ? [span[0], side === "left" ? span[1] : span[2]] : [0, 0];
    return (
      <>
        <span className={styles.num}>{line === null ? "" : line + 1}</span>
        {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events */}
        <span
          className={styles.text}
          data-side={side}
          data-marked={marked(side, line) || undefined}
          onClick={() => pick(side, line)}
        >
          {line !== null && <Code text={sideOf(side).lines[line]} from={from} to={to} />}
        </span>
      </>
    );
  };
  const row = (r: DiffRow) => (
    <div key={`${r.left}:${r.right}`} className={styles.row} data-kind={r.kind}>
      {cell("left", r)}
      {cell("right", r)}
    </div>
  );
  return (
    <section className={styles.table} aria-label="Differences">
      {folded.map((h, at) => {
        if ("rows" in h) return h.rows.map(row);
        if (open.has(`${tag}:${at}`)) return h.folded.map(row);
        return (
          <button
            key={`fold ${h.folded[0].left}`}
            type="button"
            className={styles.fold}
            onClick={() => setOpen(new Set(open).add(`${tag}:${at}`))}
          >
            {h.folded.length} unchanged lines
          </button>
        );
      })}
    </section>
  );
}
