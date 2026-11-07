// The objects under a catalog category, as in mockup 03: breadcrumbs that widen the list, filters by text and pack,
// and a table sorted by any column or a grid of pictures. A click shows an object in the inspector; a double click
// or Enter opens it.
import { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { ObjectSummary } from "../../api/ObjectSummary";
import { ALL_OBJECTS, byPath, catalogCrumbs } from "../../lib/catalog";
import { useEditors, usePicked } from "../../lib/editors";
import { useCatalog, useObjects, usePacks } from "../../lib/queries";
import { navigate, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { Thumbnail } from "../../ui/Thumbnail";
import { NEEDS, firstDesc, matches, money, packOf, rating, sortObjects, type Sort, type SortKey } from "./objects";
import styles from "./CatalogView.module.css";
import { listCount, num } from "../../lib/format";
import { useGridSelection } from "../../lib/grid";
import { Note, QueryState } from "../../ui/Note";
import { Select } from "../../ui/Select";
import { Segmented } from "../../ui/Segmented";
import { ObjectGrid } from "./ObjectGrid";

const LAYOUTS = [
  ["table", "Table"],
  ["grid", "Grid"],
] as const;

const ROW_HEIGHT = 40;

// Fixed column widths: sized to their content, columns would shift as the virtualized rows change. The name
// column takes the rest of the width, and at least NAME_WIDTH.
const NAME_WIDTH = 280;
const WIDTHS = { category: 170, price: 84, need: 88, environment: 108, pack: 72, library: 200 };
const needWidth = (need: string) => (need === "environment" ? WIDTHS.environment : WIDTHS.need);

const open = (o: ObjectSummary) => navigate({ view: "resource", key: o.uri });

/** Which object a row is: several definitions can share a GUID, so the OBJD's key goes with it. */
const idOf = (o: ObjectSummary) => `${o.key} ${o.uri}`;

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
  const [pack, setPack] = useState("");
  const [layout, setLayout] = useState<"table" | "grid">("table");
  const packList = usePacks().data;
  const [sort, setSort] = useState<Sort>({ key: "name", desc: false });
  // The selection belongs to the list it was made in; widening the list drops it, as it does in the inspector.
  const route: Route = { view: "catalog", path };
  const picked = usePicked(tabId, route, "object");
  const selected = picked && idOf(picked.object);

  const categories = useMemo(() => byPath(catalog.data ?? []), [catalog.data]);
  const categoryName = (p: string) => categories.get(p)?.name ?? p;
  const all = useMemo(() => objects.data?.items ?? [], [objects.data]);
  const needs = useMemo(() => NEEDS.filter(([n]) => all.some((o) => rating(o, n) !== 0)), [all]);
  const several = useMemo(() => new Set(all.map((o) => o.category)).size > 1, [all]);
  // The list's packs in load order, then any the pack list doesn't name (Downloads).
  const packs = useMemo(() => {
    const present = new Set(all.map(packOf));
    const order = packList?.map((p) => p.code) ?? [];
    return [...order.filter((p) => present.has(p)), ...[...present].filter((p) => !order.includes(p))];
  }, [all, packList]);
  const rows = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    const shown = all.filter((o) => (!needle || matches(o, needle)) && (!pack || packOf(o) === pack));
    return sortObjects(shown, sort, (p) => categories.get(p)?.name ?? p);
  }, [all, filter, pack, sort, categories]);

  const scroller = useRef<HTMLDivElement>(null);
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

  const grid = useGridSelection({
    id: `${tabId}-objects`,
    rows,
    at,
    select: (index) => {
      pick(tabId, route, { kind: "object", object: rows[index] });
      virtual.scrollToIndex(index);
    },
    open,
    page: () => Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW_HEIGHT) - 1),
  });
  const onSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, desc: !s.desc } : { key, desc: firstDesc(key) }));

  const title = path ? (categories.get(path)?.name ?? path.split("/").pop()) : ALL_OBJECTS;
  const total = all.length;
  const noun = total === 1 ? "object" : "objects";
  const daemonTotal = objects.data?.total ?? total;
  const count =
    daemonTotal > total
      ? listCount(rows.length, total, daemonTotal, "object")
      : rows.length === total
        ? `${num(total)} ${noun}`
        : `${num(rows.length)} of ${num(total)} ${noun}`;

  return (
    <div className={styles.view}>
      <LocationBar crumbs={catalogCrumbs(catalog.data, path)} />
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
        {packs.length > 1 && (
          <Select aria-label="Pack" value={pack} onChange={(e) => setPack(e.target.value)}>
            <option value="">All packs</option>
            {packs.map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </Select>
        )}
        {objects.isSuccess && <span className={styles.count}>{count}</span>}
        <Segmented label="Layout" options={LAYOUTS} value={layout} onChange={setLayout} />
      </div>
      <QueryState query={objects} className={styles.note} />
      {objects.isSuccess && rows.length === 0 && (
        <Note className={styles.note}>{filter || pack ? "No objects match." : "No objects in this category."}</Note>
      )}
      {rows.length > 0 && layout === "grid" && (
        <ObjectGrid
          id={`${tabId}-cards`}
          objects={rows}
          at={at}
          select={(index) => pick(tabId, route, { kind: "object", object: rows[index] })}
          open={open}
        />
      )}
      {rows.length > 0 && layout === "table" && (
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
            aria-label="Objects"
            aria-rowcount={rows.length + 1}
            {...grid.grid}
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
                    {...grid.row(v.index)}
                    aria-rowindex={v.index + 2}
                    className={styles.row}
                  >
                    <td className={styles.name} title={o.name_en ? `${o.name}\n${o.name_en}` : o.name}>
                      <div className={styles.nameCell}>
                        <Thumbnail objectKey={o.key} size={32} />
                        <div className={styles.nameText}>
                          <b>{o.name}</b>
                          {o.name_en ? (
                            <small lang="en">{o.name_en}</small>
                          ) : (
                            o.definition && o.definition !== o.name && <small>{o.definition}</small>
                          )}
                        </div>
                      </div>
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
