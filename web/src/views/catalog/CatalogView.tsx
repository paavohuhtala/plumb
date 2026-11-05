// The objects under a catalog category, as in mockup 03: breadcrumbs that widen the list, a filter, and a table
// sorted by any column. A click shows an object in the inspector; a double click or Enter opens it.
import { useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { ObjectSummary } from "../../api/ObjectSummary";
import { ALL_OBJECTS, byPath, trail } from "../../lib/catalog";
import { useEditors } from "../../lib/editors";
import { useCatalog, useObjects } from "../../lib/queries";
import { navigate } from "../../route";
import { Icon } from "../../ui/Icon";
import { SearchField } from "../../ui/SearchField";
import { NEEDS, firstDesc, matches, money, packOf, rating, sortObjects, type Sort, type SortKey } from "./objects";
import styles from "./CatalogView.module.css";

const ROW_HEIGHT = 40;

const thousands = (x: number) => x.toLocaleString("en-US");

// Fixed column widths: sized to their content, columns would shift as the virtualized rows change. The name
// column takes the rest of the width, and at least NAME_WIDTH.
const NAME_WIDTH = 280;
const WIDTHS = { category: 170, price: 84, need: 88, environment: 108, pack: 72, library: 200 };
const needWidth = (need: string) => (need === "environment" ? WIDTHS.environment : WIDTHS.need);

const open = (o: ObjectSummary | undefined) => o && navigate({ view: "resource", key: o.uri });

/** Which object a row is: several definitions can share a GUID, so the OBJD's key goes with it. */
const idOf = (o: ObjectSummary) => `${o.key} ${o.uri}`;

/** The index of the row a click landed in, or -1. */
function rowOf(e: MouseEvent) {
  const tr = (e.target as HTMLElement).closest<HTMLElement>("tr[data-index]");
  return tr ? Number(tr.dataset.index) : -1;
}

function Crumbs({ path }: { path: string }) {
  const catalog = useCatalog();
  const crumbs = [{ path: "", name: ALL_OBJECTS }, ...trail(catalog.data ?? [], path)];
  return (
    <nav className={styles.crumbs} aria-label="Location">
      {crumbs.map((c, i) => (
        <span key={c.path} className={styles.crumb}>
          {i > 0 && <Icon name="right" size={10} />}
          <button
            type="button"
            aria-current={c.path === path ? "page" : undefined}
            onClick={() => navigate({ view: "catalog", path: c.path })}
          >
            {c.name}
          </button>
        </span>
      ))}
    </nav>
  );
}

function Header({
  label,
  sortKey,
  sort,
  numeric,
  onSort,
}: {
  label: string;
  sortKey: SortKey;
  sort: Sort;
  numeric?: boolean;
  onSort: (key: SortKey) => void;
}) {
  const on = sort.key === sortKey;
  return (
    <th className={numeric ? styles.num : undefined} aria-sort={on ? (sort.desc ? "descending" : "ascending") : "none"}>
      <button type="button" onClick={() => onSort(sortKey)}>
        {label}
        {on && (
          <span className={styles.arrow} aria-hidden="true">
            {sort.desc ? "▼" : "▲"}
          </span>
        )}
      </button>
    </th>
  );
}

export function CatalogView({ tabId, path }: { tabId: string; path: string }) {
  const catalog = useCatalog();
  const objects = useObjects(path);
  const pick = useEditors((s) => s.pick);
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<Sort>({ key: "name", desc: false });
  // The selection belongs to the list it was made in; widening the list drops it, as it does in the inspector.
  const [picked, setPicked] = useState<{ path: string; id: string }>();
  const selected = picked?.path === path ? picked.id : undefined;

  const categories = useMemo(() => byPath(catalog.data ?? []), [catalog.data]);
  const categoryName = (p: string) => categories.get(p)?.name ?? p;
  const all = useMemo(() => objects.data?.items ?? [], [objects.data]);
  const needs = useMemo(() => NEEDS.filter(([n]) => all.some((o) => rating(o, n) !== 0)), [all]);
  const several = useMemo(() => new Set(all.map((o) => o.category)).size > 1, [all]);
  const rows = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    const shown = needle ? all.filter((o) => matches(o, needle)) : all;
    return sortObjects(shown, sort, (p) => categories.get(p)?.name ?? p);
  }, [all, filter, sort, categories]);

  const scroller = useRef<HTMLDivElement>(null);
  // The rule is about the React Compiler, which this app doesn't use.
  // oxlint-disable-next-line react/incompatible-library
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });
  const items = virtual.getVirtualItems();
  const top = items[0]?.start ?? 0;
  const bottom = virtual.getTotalSize() - (items.at(-1)?.end ?? 0);
  const at = rows.findIndex((o) => idOf(o) === selected);

  const select = (index: number) => {
    const o = rows[index];
    if (!o) return;
    setPicked({ path, id: idOf(o) });
    pick(tabId, { view: "catalog", path }, { kind: "object", object: o });
    virtual.scrollToIndex(index);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW_HEIGHT) - 1);
    const moves: Record<string, number> = {
      ArrowDown: at + 1,
      ArrowUp: Math.max(0, at - 1),
      PageDown: at + page,
      PageUp: Math.max(0, at - page),
      Home: 0,
      End: rows.length - 1,
    };
    if (e.key in moves) {
      e.preventDefault();
      select(Math.min(rows.length - 1, moves[e.key]));
    } else if (e.key === "Enter") {
      e.preventDefault();
      open(rows[at]);
    }
  };
  const onSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, desc: !s.desc } : { key, desc: firstDesc(key) }));

  const title = path ? (categories.get(path)?.name ?? path.split("/").pop()) : ALL_OBJECTS;
  const total = all.length;
  const noun = total === 1 ? "object" : "objects";
  const count =
    rows.length === total ? `${thousands(total)} ${noun}` : `${thousands(rows.length)} of ${thousands(total)} ${noun}`;

  return (
    <div className={styles.view}>
      <div className={styles.bar}>
        <Crumbs path={path} />
      </div>
      <div className={styles.head}>
        <h2>{title}</h2>
      </div>
      <div className={styles.toolbar}>
        <SearchField
          className={styles.filter}
          label="Filter by name, GUID or library"
          value={filter}
          onChange={setFilter}
        />
        {objects.isSuccess && <span className={styles.count}>{count}</span>}
      </div>
      {objects.isPending && <p className={styles.note}>Loading</p>}
      {objects.error && <p className={styles.error}>{objects.error.message}</p>}
      {objects.isSuccess && rows.length === 0 && (
        <p className={styles.note}>{filter ? "No objects match." : "No objects in this category."}</p>
      )}
      {rows.length > 0 && (
        <div ref={scroller} className={styles.scroller}>
          <table
            className={styles.table}
            style={{
              minWidth:
                NAME_WIDTH +
                (several ? WIDTHS.category : 0) +
                WIDTHS.price +
                needs.reduce((w, [n]) => w + needWidth(n), 0) +
                WIDTHS.pack +
                WIDTHS.library,
            }}
            role="grid"
            aria-label="Objects"
            aria-rowcount={rows.length + 1}
            aria-activedescendant={at >= 0 ? `${tabId}-row-${at}` : undefined}
            tabIndex={0}
            onKeyDown={onKeyDown}
            onClick={(e) => select(rowOf(e))}
            onDoubleClick={(e) => open(rows[rowOf(e)])}
          >
            <colgroup>
              <col />
              {several && <col style={{ width: WIDTHS.category }} />}
              <col style={{ width: WIDTHS.price }} />
              {needs.map(([n]) => (
                <col key={n} style={{ width: needWidth(n) }} />
              ))}
              <col style={{ width: WIDTHS.pack }} />
              <col style={{ width: WIDTHS.library }} />
            </colgroup>
            <thead>
              <tr aria-rowindex={1}>
                <Header label="Name" sortKey="name" sort={sort} onSort={onSort} />
                {several && <Header label="Category" sortKey="category" sort={sort} onSort={onSort} />}
                <Header label="Price" sortKey="price" sort={sort} numeric onSort={onSort} />
                {needs.map(([n, name]) => (
                  <Header key={n} label={name} sortKey={`need:${n}`} sort={sort} numeric onSort={onSort} />
                ))}
                <Header label="Pack" sortKey="pack" sort={sort} onSort={onSort} />
                <Header label="Library" sortKey="library" sort={sort} onSort={onSort} />
              </tr>
            </thead>
            <tbody>
              {top > 0 && <tr aria-hidden="true" style={{ height: top }} />}
              {items.map((v) => {
                const o = rows[v.index];
                return (
                  <tr
                    // Rows hold no state, so each keeps its place in the window and takes the object shown there.
                    key={v.key}
                    id={`${tabId}-row-${v.index}`}
                    data-index={v.index}
                    aria-rowindex={v.index + 2}
                    aria-selected={idOf(o) === selected}
                    className={styles.row}
                  >
                    <td className={styles.name} title={o.name}>
                      <b>{o.name}</b>
                      {o.definition && o.definition !== o.name && <small>{o.definition}</small>}
                    </td>
                    {several && <td className={styles.dim}>{categoryName(o.category)}</td>}
                    <td className={styles.num}>{money(o.price)}</td>
                    {needs.map(([n]) => (
                      <td key={n} className={styles.num}>
                        {rating(o, n) || ""}
                      </td>
                    ))}
                    <td>{packOf(o)}</td>
                    <td className={styles.dim}>{o.library}</td>
                  </tr>
                );
              })}
              {bottom > 0 && <tr aria-hidden="true" style={{ height: bottom }} />}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
