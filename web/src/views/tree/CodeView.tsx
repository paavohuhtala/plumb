// A source's text, read-only: line numbers, lines of tokens, and the nodes each line holds. A token that names
// something is a link: a click highlights it everywhere, a double click opens what it names, or for a label goes
// to its node. Hovering a call peeks at the tree. A click on a line selects its nodes, which the tree's other views
// share; the selection scrolls into view wherever it was made.
import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { PreviewCard } from "@base-ui/react/preview-card";
import type { Source } from "../../api/Source";
import { navigate } from "../../route";
import { codeLines, highlightKey, isTree, lineNodes, nodeOf, opens, type Segment } from "./code";
import { TreePeek } from "./TreePeek";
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

const peek = PreviewCard.createHandle<string>();

type Actions = { lit: string | null; light: (target: string) => void; goTo: (node: number) => void };

function Run({ seg, actions }: { seg: Segment; actions: Actions }) {
  const kind = seg.kind ? KIND[seg.kind] : undefined;
  if (!seg.target) return kind ? <span className={kind}>{seg.text}</span> : seg.text;
  const target = seg.target;
  const key = opens(target);
  const className = [styles.ref, kind, key && styles.opens, actions.lit === highlightKey(target) && styles.lit]
    .filter(Boolean)
    .join(" ");
  const onDoubleClick = () => {
    const node = seg.kind === "label" ? nodeOf(target) : null;
    if (key) navigate({ view: "resource", key });
    else if (node !== null) actions.goTo(node);
  };
  const button = (
    <button type="button" className={className} onClick={() => actions.light(target)} onDoubleClick={onDoubleClick}>
      {seg.text}
    </button>
  );
  return isTree(target) ? <PreviewCard.Trigger handle={peek} payload={target} delay={400} render={button} /> : button;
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
  const linesRef = useRef<HTMLDivElement>(null);
  const actions: Actions = {
    lit,
    light: (target) => setLit((t) => (t === highlightKey(target) ? null : highlightKey(target))),
    goTo: (node) => onSelect([node]),
  };
  const pickLine = (e: MouseEvent) => {
    const line = (e.target as HTMLElement).closest<HTMLElement>("[data-line]");
    const on = line && nodes.get(Number(line.dataset.line));
    if (on) onSelect(on);
  };

  // Runs when the selection or the text changes, after the lines are marked; it reads them from the DOM.
  useEffect(() => {
    linesRef.current?.querySelector("[data-selected]")?.scrollIntoView({ block: "nearest" });
    // oxlint-disable-next-line react/exhaustive-effect-dependencies
  }, [selected, lines]);

  return (
    <section className={styles.code} aria-label={label}>
      <div className={styles.gutter} aria-hidden="true">
        {lines.map((_, i) => (
          // Line numbers are positions.
          // oxlint-disable-next-line react/no-array-index-key
          <div key={i}>{i + 1}</div>
        ))}
      </div>
      {/* A click on a line selects its nodes; keyboard selection comes with the graph. */}
      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events */}
      <div className={styles.lines} onClick={pickLine} ref={linesRef}>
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
                <Run key={j} seg={seg} actions={actions} />
              ))}
            </div>
          );
        })}
      </div>
      <PreviewCard.Root handle={peek}>
        {({ payload }) => (
          <PreviewCard.Portal>
            <PreviewCard.Positioner side="bottom" align="start" sideOffset={6} className={styles.peekPositioner}>
              <PreviewCard.Popup className={styles.peek}>{payload && <TreePeek target={payload} />}</PreviewCard.Popup>
            </PreviewCard.Positioner>
          </PreviewCard.Portal>
        )}
      </PreviewCard.Root>
    </section>
  );
}
