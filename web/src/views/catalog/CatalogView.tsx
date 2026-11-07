// The objects under a catalog category, as in mockup 03: breadcrumbs that widen the list, filters by text and pack,
// and a table sorted by any column or a grid of pictures. A click shows an object in the inspector; a double click
// or Enter opens it. Build mode's floors and walls are patterns, listed by PatternCatalog.
import { useMemo, useState } from "react";
import type { ObjectSummary } from "../../api/ObjectSummary";
import { ALL_OBJECTS, byPath, catalogCrumbs, patternPathOf } from "../../lib/catalog";
import { useEditors, usePicked } from "../../lib/editors";
import { useCatalog, useObjects, usePacks } from "../../lib/queries";
import { navigate, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { Thumbnail } from "../../ui/Thumbnail";
import { NEEDS, firstDesc, matches, money, packOf, rating, sortObjects, type Sort, type SortKey } from "./objects";
import styles from "./CatalogView.module.css";
import { listCount, num } from "../../lib/format";
import { DataTable, type Column } from "../../ui/DataTable";
import { Note, QueryState } from "../../ui/Note";
import { Select } from "../../ui/Select";
import { Segmented } from "../../ui/Segmented";
import { ObjectGrid } from "./ObjectGrid";
import { PatternCatalog } from "./PatternCatalog";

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

/** A column header that sorts by its column. */
function SortButton({
  label,
  sortKey,
  sort,
  onSort,
}: {
  label: string;
  sortKey: SortKey;
  sort: Sort;
  onSort: (key: SortKey) => void;
}) {
  const on = sort.key === sortKey;
  return (
    <button type="button" onClick={() => onSort(sortKey)}>
      {label}
      {on && (
        <span className={styles.arrow} aria-hidden="true">
          {sort.desc ? "▼" : "▲"}
        </span>
      )}
    </button>
  );
}

function objectColumns({
  sort,
  onSort,
  several,
  needs,
  categoryName,
}: {
  sort: Sort;
  onSort: (key: SortKey) => void;
  several: boolean;
  needs: readonly (readonly [string, string])[];
  categoryName: (path: string) => string;
}): Column<ObjectSummary>[] {
  const sorted = (key: SortKey): Column<ObjectSummary>["sort"] =>
    sort.key === key ? (sort.desc ? "descending" : "ascending") : "none";
  const column = (
    id: SortKey,
    label: string,
    rest: Partial<Column<ObjectSummary>> & Pick<Column<ObjectSummary>, "cell">,
  ) =>
    ({
      id,
      header: <SortButton label={label} sortKey={id} sort={sort} onSort={onSort} />,
      sort: sorted(id),
      ...rest,
    }) satisfies Column<ObjectSummary>;
  const columns: Column<ObjectSummary>[] = [
    column("name", "Name", {
      className: styles.name,
      cellTitle: (o) => (o.name_en ? `${o.name}\n${o.name_en}` : o.name),
      cell: (o) => (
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
      ),
    }),
    ...(several
      ? [
          column("category", "Category", {
            width: WIDTHS.category,
            className: styles.dim,
            cell: (o) => categoryName(o.category),
          }),
        ]
      : []),
    column("price", "Price", { width: WIDTHS.price, numeric: true, cell: (o) => money(o.price) }),
    ...needs.map(([n, name]) =>
      column(`need:${n}`, name, { width: needWidth(n), numeric: true, cell: (o) => rating(o, n) || "" }),
    ),
    column("pack", "Pack", { width: WIDTHS.pack, cell: (o) => packOf(o) }),
    column("library", "Library", { width: WIDTHS.library, className: styles.dim, cell: (o) => o.library }),
  ];
  return columns;
}

/** A catalog path's list: Build mode's floors and walls are patterns, everything else objects. */
export function CatalogView({ tabId, path }: { tabId: string; path: string }) {
  const patterns = patternPathOf(path);
  return patterns ? (
    <PatternCatalog tabId={tabId} path={path} kind={patterns.kind} subsort={patterns.subsort} />
  ) : (
    <ObjectCatalog tabId={tabId} path={path} />
  );
}

function ObjectCatalog({ tabId, path }: { tabId: string; path: string }) {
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

  const at = rows.findIndex((o) => idOf(o) === selected);

  const onSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, desc: !s.desc } : { key, desc: firstDesc(key) }));

  const columns = objectColumns({ sort, onSort, several, needs, categoryName });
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
        <DataTable
          label="Objects"
          rows={rows}
          columns={columns}
          // Several definitions can share a GUID, so the OBJD's key goes with it.
          rowKey={idOf}
          rowHeight={ROW_HEIGHT}
          minWidth={
            NAME_WIDTH +
            (several ? WIDTHS.category : 0) +
            WIDTHS.price +
            needs.reduce((w, [n]) => w + needWidth(n), 0) +
            WIDTHS.pack +
            WIDTHS.library
          }
          selection={{
            id: `${tabId}-objects`,
            at,
            select: (index) => pick(tabId, route, { kind: "object", object: rows[index] }),
            open,
          }}
        />
      )}
    </div>
  );
}
