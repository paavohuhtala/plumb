// A source's text, read-only: line numbers, lines of tokens, and the nodes each line holds. A token that names
// something is a link: a click highlights it everywhere, a double click opens what it names, or for a label goes
// to its node. Hovering a call peeks at the tree. A click on a line selects its nodes, which the tree's other views
// share; the selection scrolls into view wherever it was made. The arrow keys step through the lines with nodes,
// Enter opens the line's first call, and Escape clears the selection.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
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

/** Scrolls the nearest scrolling ancestor so `el` is in view, up and down only: a line is wider than the view, so
 *  scrolling it in sideways would hide the line numbers. */
function revealVertically(el: HTMLElement) {
  let box = el.parentElement;
  while (box && !(box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY)))
    box = box.parentElement;
  if (!box) return;
  const top = el.getBoundingClientRect().top - box.getBoundingClientRect().top;
  if (top < 0) box.scrollTop += top;
  else if (top + el.offsetHeight > box.clientHeight) box.scrollTop += top + el.offsetHeight - box.clientHeight;
}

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
  const steps = useMemo(() => [...nodes.keys()].toSorted((a, b) => a - b), [nodes]);
  const onKeyDown = (e: KeyboardEvent) => {
    const at = steps.findIndex((l) => nodes.get(l)!.some((n) => selected.includes(n)));
    const to: Record<string, number> = {
      ArrowDown: at < 0 ? 0 : Math.min(steps.length - 1, at + 1),
      ArrowUp: at < 0 ? 0 : Math.max(0, at - 1),
      Home: 0,
      End: steps.length - 1,
    };
    if (e.key in to && steps.length) {
      e.preventDefault();
      onSelect(nodes.get(steps[to[e.key]])!);
    } else if (e.key === "Enter" && at >= 0) {
      const call = lines[steps[at]].find((s) => s.kind === "call" && s.target && opens(s.target));
      if (!call) return;
      e.preventDefault();
      navigate({ view: "resource", key: opens(call.target!)! });
    } else if (e.key === "Escape") {
      onSelect([]);
      setLit(null);
    }
  };

  // Runs when the selection or the text changes, after the lines are marked; it reads them from the DOM.
  useEffect(() => {
    const line = linesRef.current?.querySelector<HTMLElement>("[data-selected]");
    if (line) revealVertically(line);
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
      {/* The lines take focus for the keys above; a selection is of nodes, not of text. */}
      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/no-noninteractive-tabindex */}
      <div className={styles.lines} onClick={pickLine} onKeyDown={onKeyDown} tabIndex={0} ref={linesRef}>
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
