// A catalog list as pictures, for finding an item by how it looks: cards in as many columns as fit, virtualized
// by row. The arrow keys move the selection across and down, a click selects, and Enter or a double click opens.
// Cards flow into as many columns as fit, which table rows and cells can't lay out, so the grid's parts are roles.
// With `group`, each run of items sharing a heading, which the items must be sorted by, starts under that heading.
/* oxlint-disable jsx-a11y/prefer-tag-over-role */
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type ComponentType } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { num } from "../../lib/format";
import styles from "./CatalogView.module.css";

const CARD_WIDTH = 128;
const ROW_HEIGHT = 158;
const HEADING_HEIGHT = 40;
const PAD = 18;

/** How many cards fit across `width`. */
const columnsIn = (width: number) => Math.max(1, Math.floor((width - 2 * PAD) / CARD_WIDTH));

/** The index of the card an event landed in, or -1. */
const cardOf = (e: MouseEvent) =>
  Number((e.target as HTMLElement).closest<HTMLElement>("[data-index]")?.dataset.index ?? -1);

/** A row of the grid: a group's heading, or the cards `start` up to `end`. */
type Row = { heading: string; size: number } | { start: number; end: number };

/** The rows `count` items fall into, `columns` to a row, in runs of equal `heading`s. */
export function rowsOf(count: number, columns: number, heading?: (index: number) => string): Row[] {
  const rows: Row[] = [];
  let at = 0;
  while (at < count) {
    let end = at + 1;
    if (heading) {
      const name = heading(at);
      while (end < count && heading(end) === name) end++;
      rows.push({ heading: name, size: end - at });
    } else {
      end = count;
    }
    for (let start = at; start < end; start += columns) rows.push({ start, end: Math.min(start + columns, end) });
    at = end;
  }
  return rows;
}

export function CardGrid<T>({
  id,
  label,
  items,
  itemKey,
  Card,
  cardTitle,
  group,
  at,
  select,
  open,
}: {
  id: string;
  label: string;
  items: T[];
  itemKey: (item: T) => string;
  /** What a card shows inside its frame. */
  Card: ComponentType<{ item: T }>;
  cardTitle: (item: T) => string;
  /** The heading an item is listed under. */
  group?: (item: T) => string;
  /** The selected item's index, or -1. */
  at: number;
  select: (index: number) => void;
  open: (item: T) => void;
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
  const rows = useMemo(() => rowsOf(items.length, columns, group && ((i) => group(items[i]))), [items, columns, group]);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => ("heading" in rows[i] ? HEADING_HEIGHT : ROW_HEIGHT),
    overscan: 4,
  });
  const cellId = (index: number) => `${id}-cell-${index}`;
  const rowOf = (index: number) => rows.findIndex((r) => "start" in r && index >= r.start && index < r.end);
  const pick = (index: number) => {
    if (index < 0 || index >= items.length) return;
    select(index);
    virtual.scrollToIndex(rowOf(index));
  };
  /** The item `rowsDown` card rows below `from` (above, if negative) in the same column, or the last one in its row. */
  const across = (from: number, rowsDown: number) => {
    let r = rowOf(from);
    const row = rows[r];
    if (!("start" in row)) return from;
    const column = from - row.start;
    for (let n = Math.abs(rowsDown); n > 0; n--) {
      let next = r + Math.sign(rowsDown);
      if (rows[next] && "heading" in rows[next]) next += Math.sign(rowsDown);
      if (!rows[next]) break;
      r = next;
    }
    const target = rows[r];
    return "start" in target ? Math.min(target.start + column, target.end - 1) : from;
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW_HEIGHT) - 1);
    const from = Math.max(at, 0);
    const moves: Record<string, () => number> = {
      ArrowRight: () => from + 1,
      ArrowLeft: () => from - 1,
      ArrowDown: () => across(from, 1),
      ArrowUp: () => across(from, -1),
      PageDown: () => across(from, page),
      PageUp: () => across(from, -page),
      Home: () => 0,
      End: () => items.length - 1,
    };
    if (e.key in moves) {
      e.preventDefault();
      pick(Math.min(items.length - 1, Math.max(0, at < 0 ? 0 : moves[e.key]())));
    } else if (e.key === "Enter" && items[at]) {
      e.preventDefault();
      open(items[at]);
    }
  };
  return (
    <div ref={scroller} className={styles.scroller}>
      <div
        role="grid"
        aria-label={label}
        aria-rowcount={rows.length}
        aria-colcount={columns}
        tabIndex={0}
        aria-activedescendant={at >= 0 ? cellId(at) : undefined}
        className={styles.cards}
        style={{ height: virtual.getTotalSize() }}
        onKeyDown={onKeyDown}
        onClick={(e) => pick(cardOf(e))}
        onDoubleClick={(e) => {
          const item = items[cardOf(e)];
          if (item) open(item);
        }}
      >
        {virtual.getVirtualItems().map((v) => {
          const row = rows[v.index];
          const place = { transform: `translateY(${v.start}px)` };
          if ("heading" in row) {
            return (
              <div key={v.key} role="row" aria-rowindex={v.index + 1} className={styles.cardRow} style={place}>
                <div role="rowheader" className={styles.groupHead}>
                  {row.heading}
                  <span className={styles.dim}>{num(row.size)}</span>
                </div>
              </div>
            );
          }
          return (
            <div
              key={v.key}
              role="row"
              aria-rowindex={v.index + 1}
              className={styles.cardRow}
              style={{ ...place, gridTemplateColumns: `repeat(${columns}, ${CARD_WIDTH}px)` }}
            >
              {items.slice(row.start, row.end).map((item, i) => {
                const index = row.start + i;
                return (
                  <div
                    key={itemKey(item)}
                    role="gridcell"
                    id={cellId(index)}
                    data-index={index}
                    aria-selected={index === at}
                    className={styles.card}
                    title={cardTitle(item)}
                  >
                    <Card item={item} />
                  </div>
                );
              })}
            </div>
          );
        })}
      </div>
    </div>
  );
}
