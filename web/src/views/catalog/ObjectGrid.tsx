// A catalog list as pictures, for finding an object by how it looks: cards in as many columns as fit, virtualized
// by row. The arrow keys move the selection across and down, a click selects, and Enter or a double click opens.
// Cards flow into as many columns as fit, which table rows and cells can't lay out, so the grid's parts are roles.
/* oxlint-disable jsx-a11y/prefer-tag-over-role */
import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { ObjectSummary } from "../../api/ObjectSummary";
import { Thumbnail } from "../../ui/Thumbnail";
import { money } from "./objects";
import styles from "./CatalogView.module.css";

const CARD_WIDTH = 128;
const ROW_HEIGHT = 158;
const PAD = 18;

/** How many cards fit across `width`. */
const columnsIn = (width: number) => Math.max(1, Math.floor((width - 2 * PAD) / CARD_WIDTH));

/** The index of the card an event landed in, or -1. */
const cardOf = (e: MouseEvent) =>
  Number((e.target as HTMLElement).closest<HTMLElement>("[data-index]")?.dataset.index ?? -1);

export function ObjectGrid({
  id,
  objects,
  at,
  select,
  open,
}: {
  id: string;
  objects: ObjectSummary[];
  /** The selected object's index, or -1. */
  at: number;
  select: (index: number) => void;
  open: (o: ObjectSummary) => void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const [columns, setColumns] = useState(4);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return undefined;
    const observer = new ResizeObserver(() => setColumns(columnsIn(el.clientWidth)));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const rowCount = Math.ceil(objects.length / columns);
  const virtual = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 4,
  });
  const cellId = (index: number) => `${id}-cell-${index}`;
  const pick = (index: number) => {
    if (index < 0 || index >= objects.length) return;
    select(index);
    virtual.scrollToIndex(Math.floor(index / columns));
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW_HEIGHT) - 1) * columns;
    const from = Math.max(at, 0);
    const moves: Record<string, number> = {
      ArrowRight: from + 1,
      ArrowLeft: from - 1,
      ArrowDown: from + columns,
      ArrowUp: from - columns,
      PageDown: from + page,
      PageUp: from - page,
      Home: 0,
      End: objects.length - 1,
    };
    if (e.key in moves) {
      e.preventDefault();
      pick(Math.min(objects.length - 1, Math.max(0, at < 0 ? 0 : moves[e.key])));
    } else if (e.key === "Enter" && objects[at]) {
      e.preventDefault();
      open(objects[at]);
    }
  };
  return (
    <div ref={scroller} className={styles.scroller}>
      <div
        role="grid"
        aria-label="Objects"
        aria-rowcount={rowCount}
        aria-colcount={columns}
        tabIndex={0}
        aria-activedescendant={at >= 0 ? cellId(at) : undefined}
        className={styles.cards}
        style={{ height: virtual.getTotalSize() }}
        onKeyDown={onKeyDown}
        onClick={(e) => pick(cardOf(e))}
        onDoubleClick={(e) => {
          const o = objects[cardOf(e)];
          if (o) open(o);
        }}
      >
        {virtual.getVirtualItems().map((v) => (
          <div
            key={v.key}
            role="row"
            aria-rowindex={v.index + 1}
            className={styles.cardRow}
            style={{
              transform: `translateY(${v.start}px)`,
              gridTemplateColumns: `repeat(${columns}, ${CARD_WIDTH}px)`,
            }}
          >
            {objects.slice(v.index * columns, (v.index + 1) * columns).map((o, i) => {
              const index = v.index * columns + i;
              return (
                <div
                  key={`${o.key} ${o.uri}`}
                  role="gridcell"
                  id={cellId(index)}
                  data-index={index}
                  aria-selected={index === at}
                  className={styles.card}
                  title={o.name_en ? `${o.name}\n${o.name_en}` : o.name}
                >
                  <Thumbnail objectKey={o.key} size={72} />
                  <span className={styles.cardName}>{o.name}</span>
                  <span className={styles.dim}>{money(o.price)}</span>
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}
