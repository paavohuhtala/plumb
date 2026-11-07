// The floors or walls Build mode offers, as a grid of swatches: the texture of each, flat, as the game draws it
// outside a lot. Filters by text, subsort and pack; patterns the catalog doesn't offer are shown on request. A click
// shows a pattern in the inspector; a double click or Enter opens its definition.
import { useMemo, useState } from "react";
import type { PatternKind } from "../../api/PatternKind";
import type { PatternSummary } from "../../api/PatternSummary";
import { PATTERN_PATHS, catalogCrumbs, categoryName, subsortName, subsortOf } from "../../lib/catalog";
import { useEditors, usePicked } from "../../lib/editors";
import { num } from "../../lib/format";
import { useCatalog, usePacks, usePatterns } from "../../lib/queries";
import { navigate, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Note, QueryState } from "../../ui/Note";
import { SearchField } from "../../ui/SearchField";
import { Select } from "../../ui/Select";
import { CardGrid } from "./CardGrid";
import { PatternSwatch } from "./PatternSwatch";
import { SORTS, filterPatterns, groupOf, packOf, sortPatterns, type PatternSort } from "./patterns";
import styles from "./CatalogView.module.css";

/** Which pattern a card is: two packages can define one GUID. */
export const patternId = (p: PatternSummary) => `${p.uri} ${p.resource ?? ""}`;

/** Opens what defines the pattern: its XOBJ, or for a script's pattern its material. */
const open = (p: PatternSummary) => {
  const key = p.resource ?? p.material_key;
  if (key) navigate({ view: "resource", key });
};

function PatternCard({ item: p }: { item: PatternSummary }) {
  return (
    <>
      <PatternSwatch pattern={p} size={72} game />
      <span className={styles.cardName}>{p.name}</span>
      <span className={styles.dim}>{packOf(p)}</span>
    </>
  );
}

const noun = (kind: PatternKind) => (kind === "floor" ? "floor" : "wall");

/** The subsorts of `list` with how many patterns each has, by name. */
function subsortsOf(list: PatternSummary[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const p of list) counts.set(subsortOf(p), (counts.get(subsortOf(p)) ?? 0) + 1);
  return [...counts].toSorted((a, b) => a[0].localeCompare(b[0]));
}

/** The floors or walls, or one `subsort` of them, as the catalog path says. */
export function PatternCatalog({
  tabId,
  path,
  kind,
  subsort = "",
}: {
  tabId: string;
  path: string;
  kind: PatternKind;
  subsort?: string;
}) {
  const catalog = useCatalog();
  const patterns = usePatterns(kind);
  const pick = useEditors((s) => s.pick);
  const packList = usePacks().data;
  const [filter, setFilter] = useState("");
  const [pack, setPack] = useState("");
  const [hidden, setHidden] = useState(false);
  const [sort, setSort] = useState<PatternSort>("name");
  const route: Route = { view: "catalog", path };
  const picked = usePicked(tabId, route, "pattern");
  const selected = picked && patternId(picked.pattern);

  const all = useMemo(() => patterns.data?.items ?? [], [patterns.data]);
  const offered = useMemo(() => all.filter((p) => p.listed), [all]);
  const shown = hidden ? all : offered;
  const subsorts = useMemo(() => subsortsOf(shown), [shown]);
  const packs = useMemo(() => {
    const present = new Set(shown.map(packOf));
    const order = packList?.map((p) => p.code) ?? [];
    return [...order.filter((p) => present.has(p)), ...[...present].filter((p) => !order.includes(p))];
  }, [shown, packList]);
  const rows = useMemo(
    () => sortPatterns(filterPatterns(all, { text: filter, subsort, pack, hidden }), sort),
    [all, filter, subsort, pack, hidden, sort],
  );
  const at = rows.findIndex((p) => patternId(p) === selected);

  const title = categoryName(catalog.data, path);
  const total = shown.length;
  const unit = noun(kind);
  const plural = total === 1 ? unit : `${unit}s`;
  const count = rows.length === total ? `${num(total)} ${plural}` : `${num(rows.length)} of ${num(total)} ${plural}`;
  const filtered = !!(filter || subsort || pack);

  return (
    <div className={styles.view}>
      <LocationBar crumbs={catalogCrumbs(catalog.data, path)} />
      <div className={styles.head}>
        <h2>{title}</h2>
      </div>
      <div className={styles.toolbar}>
        <SearchField
          className={styles.filter}
          label="Filter by name, material or GUID"
          value={filter}
          onChange={setFilter}
        />
        <Select
          aria-label="Subsort"
          value={subsort}
          onChange={(e) =>
            navigate({
              view: "catalog",
              path: e.target.value ? `${PATTERN_PATHS[kind]}/${e.target.value}` : PATTERN_PATHS[kind],
            })
          }
        >
          <option value="">All subsorts</option>
          {subsorts.map(([s, n]) => (
            <option key={s} value={s}>
              {subsortName(s)} ({num(n)})
            </option>
          ))}
        </Select>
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
        <Select aria-label="Sort" value={sort} onChange={(e) => setSort(e.target.value as PatternSort)}>
          {SORTS.map(([s, name]) => (
            <option key={s} value={s}>
              Sort by {name.toLowerCase()}
            </option>
          ))}
        </Select>
        {all.length > offered.length && (
          <label className={styles.check}>
            <input type="checkbox" checked={hidden} onChange={(e) => setHidden(e.target.checked)} />
            Show {num(all.length - offered.length)} not in the catalog
          </label>
        )}
        {patterns.isSuccess && <span className={styles.count}>{count}</span>}
      </div>
      <QueryState query={patterns} className={styles.note} />
      {patterns.isSuccess && rows.length === 0 && (
        <Note className={styles.note}>{filtered ? `No ${unit}s match.` : `No ${unit}s loaded.`}</Note>
      )}
      {rows.length > 0 && (
        <CardGrid
          id={`${tabId}-patterns`}
          label={title}
          items={rows}
          itemKey={patternId}
          cardTitle={(p) => p.name}
          Card={PatternCard}
          group={subsort ? undefined : groupOf}
          at={at}
          select={(index) => pick(tabId, route, { kind: "pattern", pattern: rows[index] })}
          open={open}
        />
      )}
    </div>
  );
}
