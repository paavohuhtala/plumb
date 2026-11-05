// A source's text, read-only: line numbers, lines of tokens, and the nodes each line holds. A token that names
// something is a link: a click highlights it everywhere, a double click opens what it names. A click on a line
// selects its nodes, which the tree page shares with its other views.
import { useMemo, useState, type MouseEvent } from "react";
import type { Source } from "../../api/Source";
import { navigate } from "../../route";
import { codeLines, lineNodes, opens, type Segment } from "./code";
import styles from "./CodeView.module.css";

/** Classes for token kinds; operators and plain text take the line's colour. */
const KIND: Record<string, string | undefined> = {
  keyword: styles.kw,
  name: styles.var,
  call: styles.fn,
  primitive: styles.ex,
  number: styles.num,
  string: styles.str,
  comment: styles.cmt,
  constant: styles.con,
  label: styles.lbl,
  anchor: styles.lbl,
};

function Run({ seg, lit, onLight }: { seg: Segment; lit: string | null; onLight: (target: string) => void }) {
  const kind = seg.kind ? KIND[seg.kind] : undefined;
  if (!seg.target) return kind ? <span className={kind}>{seg.text}</span> : seg.text;
  const target = seg.target;
  return (
    <button
      type="button"
      className={[styles.ref, kind, lit === target ? styles.lit : undefined].filter(Boolean).join(" ")}
      title={target.replace(/^plumb:/, "")}
      onClick={() => onLight(target)}
      onDoubleClick={() => opens(target) && navigate({ view: "resource", key: target })}
    >
      {seg.text}
    </button>
  );
}

export function CodeView({
  source,
  label,
  selected,
  onSelect,
}: {
  source: Source;
  label: string;
  selected: readonly number[];
  onSelect: (nodes: number[]) => void;
}) {
  const lines = useMemo(() => codeLines(source.text, source.tokens), [source]);
  const nodes = useMemo(() => lineNodes(source.map), [source]);
  const [lit, setLit] = useState<string | null>(null);
  const light = (target: string) => setLit((t) => (t === target ? null : target));
  const pickLine = (e: MouseEvent) => {
    const line = (e.target as HTMLElement).closest<HTMLElement>("[data-line]");
    const on = line && nodes.get(Number(line.dataset.line));
    if (on) onSelect(on);
  };
  return (
    <section className={styles.code} aria-label={label}>
      <div className={styles.gutter} aria-hidden="true">
        {lines.map((_, i) => (
          // Line numbers are positions.
          // oxlint-disable-next-line react/no-array-index-key
          <div key={i}>{i + 1}</div>
        ))}
      </div>
      {/* A click on a line selects its nodes; keyboard selection comes with the node map. */}
      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events */}
      <div className={styles.lines} onClick={pickLine}>
        {lines.map((segs, i) => {
          const on = nodes.get(i);
          return (
            <div
              // A line is its position in the text.
              // oxlint-disable-next-line react/no-array-index-key
              key={i}
              data-line={i}
              className={on ? styles.nodes : undefined}
              data-selected={on?.some((n) => selected.includes(n)) || undefined}
            >
              {segs.map((seg, j) => (
                // oxlint-disable-next-line react/no-array-index-key
                <Run key={j} seg={seg} lit={lit} onLight={light} />
              ))}
            </div>
          );
        })}
      </div>
    </section>
  );
}
