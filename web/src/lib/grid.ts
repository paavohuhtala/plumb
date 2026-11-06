// A list of rows as a grid that keeps the focus: arrows, Home and End (and with a page size, Page Up and Down)
// move the selection, a click selects, and Enter or a double click opens. The selected row is the grid's active
// descendant, so assistive technology follows it.
import type { KeyboardEvent, MouseEvent } from "react";

/** The index of the row an event landed in, or -1. */
export const rowOf = (e: MouseEvent) =>
  Number((e.target as HTMLElement).closest<HTMLElement>("tr[data-index]")?.dataset.index ?? -1);

/** Where a key moves the selection from `at` in `count` rows, `page` rows at a time; undefined for other keys. */
export function moveFor(key: string, at: number, count: number, page = 0): number | undefined {
  const moves: Record<string, number> = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: count - 1 };
  if (page > 0) Object.assign(moves, { PageDown: at + page, PageUp: at - page });
  return key in moves ? Math.min(count - 1, Math.max(0, moves[key])) : undefined;
}

export function useGridSelection<T>({
  id,
  rows,
  at,
  select,
  open,
  page,
}: {
  /** Unique among the page's grids, for the rows' element ids. */
  id: string;
  rows: readonly T[];
  /** The selected row's index, or -1. */
  at: number;
  /** Selects the row at an index, which exists, and brings it into view. */
  select: (index: number) => void;
  open: (row: T) => void;
  /** Rows to a page, for Page Up and Down. */
  page?: () => number;
}) {
  const rowId = (index: number) => `${id}-row-${index}`;
  const pick = (index: number) => {
    if (index >= 0 && index < rows.length) select(index);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const to = moveFor(e.key, at, rows.length, page?.());
    if (to !== undefined) {
      e.preventDefault();
      pick(to);
    } else if (e.key === "Enter" && rows[at]) {
      e.preventDefault();
      open(rows[at]);
    }
  };
  return {
    grid: {
      role: "grid",
      tabIndex: 0,
      "aria-activedescendant": at >= 0 ? rowId(at) : undefined,
      onKeyDown,
      onClick: (e: MouseEvent) => pick(rowOf(e)),
      onDoubleClick: (e: MouseEvent) => {
        const row = rows[rowOf(e)];
        if (row) open(row);
      },
    },
    row: (index: number) => ({ id: rowId(index), "data-index": index, "aria-selected": index === at }),
  };
}
