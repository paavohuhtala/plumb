// A table of rows that scrolls in its own box and draws only the rows in view, so a list of thousands costs no more
// than a screenful. With `selection` it is a grid that keeps the focus (see lib/grid.ts); without, a plain table.
// Rows may differ in height: `rowHeight` is the estimate, and each row drawn is measured. With `scrollParent` it
// scrolls with the view around it instead, so a page shows one scrollbar. When the columns don't fit, those with a
// `drop` rank leave, lowest first; below the width of the rest the table scrolls sideways.
import { useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useGridSelection } from "../lib/grid";
import styles from "./DataTable.module.css";

export type Column<T> = {
  /** Identifies the column among the table's. */
  id: string;
  /** The header cell's content; a sort button, for one. Leave it out for a column with only an `ariaLabel`. */
  header?: ReactNode;
  /** Names a column with no header text, such as one of buttons. */
  ariaLabel?: string;
  /** Hover text for the header. */
  title?: string;
  /** Pixels; columns without one share the rest. */
  width?: number;
  /** The least a column without a `width` takes, in pixels; 160 by default. */
  minWidth?: number;
  /** Leaves the table when it is too narrow for every column, lowest rank first. */
  drop?: number;
  /** Right-aligned digits. */
  numeric?: boolean;
  /** Set on the columns of a sortable table, for assistive technology. */
  sort?: "ascending" | "descending" | "none";
  /** A class for the column's cells, from the view's own styles. */
  className?: string;
  cell: (row: T, index: number) => ReactNode;
  /** Hover text for a cell. */
  cellTitle?: (row: T) => string | undefined;
};

export type Selection<T> = {
  /** Unique among the page's grids, for the rows' element ids. */
  id: string;
  /** The selected row's index, or -1. */
  at: number;
  /** Selects the row at an index; the table scrolls it into view. */
  select: (index: number) => void;
  open: (row: T) => void;
};

type Props<T> = {
  label: string;
  rows: readonly T[];
  columns: readonly Column<T>[];
  rowKey: (row: T, index: number) => string;
  /** The estimated height of a row in pixels. */
  rowHeight: number;
  /** Attributes for a row, such as a data attribute the view styles. */
  rowProps?: (row: T) => Record<string, string | boolean | undefined>;
  selection?: Selection<T>;
  /** Scrolls within this height instead of filling the space the parent gives it. */
  maxHeight?: number | string;
  /** Cells wrap their content instead of being cut at the column's edge. */
  wrap?: boolean;
  /** The table is no narrower than this, scrolling sideways below it. */
  minWidth?: number;
  /** Scrolls with this element, a scrolling ancestor, instead of in a box of its own. */
  scrollParent?: RefObject<HTMLElement | null>;
  /** Where the header sticks in the scrolling element, below anything else stuck there. */
  stickyTop?: number;
};

const FLEX_MIN = 160;

const least = <T,>(c: Column<T>) => c.width ?? c.minWidth ?? FLEX_MIN;

/** The columns that fit a width, dropping the ranked ones lowest first. */
export function fitColumns<T>(columns: readonly Column<T>[], width: number): readonly Column<T>[] {
  if (!width) return columns;
  const ranked = columns.filter((c) => c.drop !== undefined).toSorted((a, b) => a.drop! - b.drop!);
  const gone = new Set<string>();
  let total = columns.reduce((w, c) => w + least(c), 0);
  for (const c of ranked) {
    if (total <= width) break;
    gone.add(c.id);
    total -= least(c);
  }
  return gone.size ? columns.filter((c) => !gone.has(c.id)) : columns;
}

export function DataTable<T>({
  label,
  rows,
  rowKey,
  rowHeight,
  rowProps,
  selection,
  maxHeight,
  wrap,
  minWidth,
  scrollParent,
  stickyTop,
  columns: allColumns,
}: Props<T>) {
  const scroller = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  // Where the table starts in the scrolling element, when that is an ancestor.
  const [margin, setMargin] = useState(0);
  useLayoutEffect(() => {
    const own = scroller.current;
    if (!own) return;
    const seen = new ResizeObserver(() => setWidth(own.clientWidth));
    seen.observe(own);
    return () => seen.disconnect();
  }, []);
  useLayoutEffect(() => {
    const parent = scrollParent?.current;
    const own = scroller.current;
    if (!parent || !own) return;
    const measure = () =>
      setMargin(Math.round(own.getBoundingClientRect().top - parent.getBoundingClientRect().top + parent.scrollTop));
    // What's above the table moves it: the view's parts resizing, or parts coming and going.
    const resized = new ResizeObserver(measure);
    const watch = () => {
      resized.disconnect();
      for (const part of parent.children) resized.observe(part);
    };
    const changed = new MutationObserver(() => {
      watch();
      measure();
    });
    watch();
    changed.observe(parent, { childList: true });
    measure();
    return () => {
      resized.disconnect();
      changed.disconnect();
    };
  }, [scrollParent]);
  const columns = fitColumns(allColumns, width);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollParent?.current ?? scroller.current,
    scrollMargin: scrollParent ? margin : 0,
    estimateSize: () => rowHeight,
    overscan: 12,
    // A stable id per row keeps measurements when rows are added at the end.
    getItemKey: (index) => rowKey(rows[index], index),
  });
  const items = virtual.getVirtualItems();
  const shift = virtual.options.scrollMargin;
  const top = items.length ? items[0].start - shift : 0;
  const bottom = items.length ? virtual.getTotalSize() - (items.at(-1)!.end - shift) : 0;
  const narrowest = columns.reduce((w, c) => w + least(c), 0);

  const grid = useGridSelection({
    id: selection?.id ?? label,
    rows,
    at: selection?.at ?? -1,
    select: (index) => {
      selection?.select(index);
      virtual.scrollToIndex(index);
    },
    open: (row) => selection?.open(row),
    page: () =>
      Math.max(1, Math.floor(((scrollParent?.current ?? scroller.current)?.clientHeight ?? 0) / rowHeight) - 1),
  });

  return (
    <div
      ref={scroller}
      className={styles.scroller}
      data-bounded={maxHeight ? "" : undefined}
      data-inline={scrollParent ? "" : undefined}
      style={maxHeight ? { maxHeight } : undefined}
    >
      <table
        className={styles.table}
        data-wrap={wrap || undefined}
        style={{
          minWidth: Math.max(minWidth ?? 0, narrowest),
          ["--row-height" as string]: `${rowHeight}px`,
          ["--sticky-top" as string]: stickyTop ? `${stickyTop}px` : undefined,
        }}
        aria-label={label}
        aria-rowcount={rows.length + 1}
        {...(selection ? grid.grid : {})}
      >
        <colgroup>
          {columns.map((c) => (
            <col key={c.id} style={c.width ? { width: c.width } : undefined} />
          ))}
        </colgroup>
        <thead>
          <tr aria-rowindex={1}>
            {columns.map((c) => (
              <th
                key={c.id}
                className={c.numeric ? styles.num : undefined}
                aria-sort={c.sort}
                aria-label={c.ariaLabel}
                title={c.title}
              >
                {c.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {top > 0 && <tr aria-hidden="true" style={{ height: top }} />}
          {items.map((v) => {
            const row = rows[v.index];
            return (
              <tr
                key={v.key}
                ref={virtual.measureElement}
                data-index={v.index}
                {...(selection ? grid.row(v.index) : {})}
                {...rowProps?.(row)}
                aria-rowindex={v.index + 2}
                className={selection ? styles.row : undefined}
              >
                {columns.map((c) => (
                  <td
                    key={c.id}
                    className={[c.numeric ? styles.num : "", c.className ?? ""].filter(Boolean).join(" ") || undefined}
                    title={c.cellTitle?.(row)}
                  >
                    {c.cell(row, v.index)}
                  </td>
                ))}
              </tr>
            );
          })}
          {bottom > 0 && <tr aria-hidden="true" style={{ height: bottom }} />}
        </tbody>
      </table>
    </div>
  );
}
