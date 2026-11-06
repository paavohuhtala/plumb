// A package: where it is, what it is to the game, its resources by type and, for user content, what the mod does.
// The resources list is virtualized, so a package of thousands scrolls as fast as one of ten; a click shows one in
// the inspector, a double click or Enter opens it.
import { useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { Entry } from "../../api/Entry";
import type { Page } from "../../api/Page";
import { get } from "../../client";
import { useEditors } from "../../lib/editors";
import { useMods, usePackages } from "../../lib/queries";
import { href, navigate, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { sharedText } from "../mods/mods";
import styles from "./PackagePage.module.css";

const ROW_HEIGHT = 30;
const hex = (n: number) => n.toString(16).toUpperCase().padStart(8, "0");
const n = (x: number) => x.toLocaleString("en-US");

const open = (e: Entry | undefined) => e && navigate({ view: "resource", key: e.key });

/** The index of the row a click landed in, or -1. */
const rowOf = (ev: MouseEvent) =>
  Number((ev.target as HTMLElement).closest<HTMLElement>("tr[data-index]")?.dataset.index ?? -1);

const ROLES: Record<string, string> = {
  history: "An earlier copy, kept for the pack history",
  locale: "Translations",
  template: "Save data templates",
};

/** The resources whose name, type, group or instance contains `text`, ignoring case, of type `type` if one is picked. */
export function filterEntries(entries: Entry[], text: string, type: string): Entry[] {
  const q = text.trim().toLowerCase();
  return entries.filter(
    (e) =>
      (!type || e.type_name === type) &&
      (!q ||
        e.key.toLowerCase().includes(q) ||
        e.type_name.toLowerCase().includes(q) ||
        !!e.name?.toLowerCase().includes(q)),
  );
}

/** Types by how many of a package's resources they are, the commonest first. */
export function typeCounts(entries: Entry[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const e of entries) counts.set(e.type_name, (counts.get(e.type_name) ?? 0) + 1);
  return [...counts].toSorted((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

function ModSummary({ path }: { path: string }) {
  const mods = useMods();
  const mod = mods.data?.packages.find((p) => p.path === path);
  if (!mod) return null;
  return (
    <p className={styles.mod}>
      Mod, load order {mod.position + 1}: adds {n(mod.adds)}
      {mod.overrides_game > 0 && `, over the game ${n(mod.overrides_game)}`}
      {mod.conflicts > 0 && `, ${sharedText(mod)}`}.{" "}
      <button type="button" className={styles.link} onClick={() => navigate({ view: "mods", path })}>
        Open in Mods
      </button>
    </p>
  );
}

export function PackagePage({ tabId, path }: { tabId: string; path: string }) {
  const entries = useQuery({
    queryKey: ["entries", path],
    queryFn: () => get<Page<Entry>>("entries", { package: path, limit: 100000 }),
  });
  const packages = usePackages();
  const pkg = packages.data?.items.find((p) => p.path === path);
  const [text, setText] = useState("");
  const [type, setType] = useState("");
  const all = useMemo(() => entries.data?.items ?? [], [entries.data]);
  const types = useMemo(() => typeCounts(all), [all]);
  const rows = useMemo(() => filterEntries(all, text, type), [all, text, type]);
  const route: Route = { view: "package", path };
  const pick = useEditors((s) => s.pick);
  const selected = useEditors((s) => {
    const p = s.picked;
    return p?.tabId === tabId && p.at === href(route) && p.item.kind === "entry" ? p.item.entry.idx : undefined;
  });
  const scroller = useRef<HTMLDivElement>(null);
  // The rule is about the React Compiler, which this app doesn't use.
  // oxlint-disable-next-line react/incompatible-library
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 16,
  });
  const items = virtual.getVirtualItems();
  const top = items[0]?.start ?? 0;
  const bottom = virtual.getTotalSize() - (items.at(-1)?.end ?? 0);
  const at = rows.findIndex((e) => e.idx === selected);
  const resources = all.some((e) => e.resource !== 0);
  const named = all.some((e) => e.name);
  const file = path.split("/").pop() ?? path;
  const folder = pkg ? pkg.rel.split("/").slice(0, -1).join("/") : "";

  const select = (index: number) => {
    const e = rows[index];
    if (!e) return;
    pick(tabId, route, { kind: "entry", entry: e });
    virtual.scrollToIndex(index);
  };
  const onKeyDown = (ev: KeyboardEvent) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW_HEIGHT) - 1);
    const moves: Record<string, number> = {
      ArrowDown: at + 1,
      ArrowUp: Math.max(0, at - 1),
      PageDown: at + page,
      PageUp: Math.max(0, at - page),
      Home: 0,
      End: rows.length - 1,
    };
    if (ev.key in moves) {
      ev.preventDefault();
      select(Math.min(rows.length - 1, moves[ev.key]));
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      open(rows[at]);
    }
  };

  return (
    <div className={styles.view}>
      <LocationBar
        crumbs={[
          { name: pkg ? (pkg.layer === "game" ? pkg.pack : "User content") : "Package" },
          ...(folder ? [{ name: folder }] : []),
          { name: file },
        ]}
      />
      <div className={styles.head}>
        <h2>{file.replace(/\.package$/i, "")}</h2>
        <div className={styles.dim} title={path}>
          {path}
        </div>
        {pkg && ROLES[pkg.role] && <div className={styles.dim}>{ROLES[pkg.role]}</div>}
        {pkg?.error && <p className={styles.error}>{pkg.error}</p>}
        {pkg?.layer === "user" && <ModSummary path={path} />}
      </div>
      <div className={styles.toolbar}>
        <SearchField label="Filter by name, type or key" value={text} onChange={setText} />
        <select className={styles.pick} aria-label="Type" value={type} onChange={(e) => setType(e.target.value)}>
          <option value="">All types</option>
          {types.map(([t, count]) => (
            <option key={t} value={t}>
              {t} ({n(count)})
            </option>
          ))}
        </select>
        {entries.data && (
          <span className={styles.dim}>
            {rows.length === all.length ? `${n(all.length)} resources` : `${n(rows.length)} of ${n(all.length)}`}
          </span>
        )}
      </div>
      {entries.isPending && <p className={styles.note}>Loading</p>}
      {entries.error && <p className={styles.error}>{entries.error.message}</p>}
      {entries.data && rows.length === 0 && <p className={styles.note}>No resources match.</p>}
      {rows.length > 0 && (
        <div ref={scroller} className={styles.scroller}>
          <table
            className={styles.table}
            role="grid"
            aria-label="Resources"
            aria-rowcount={rows.length + 1}
            tabIndex={0}
            onKeyDown={onKeyDown}
            onClick={(ev) => select(rowOf(ev))}
            onDoubleClick={(ev) => open(rows[rowOf(ev)])}
          >
            <thead>
              <tr aria-rowindex={1}>
                <th>Type</th>
                {named && <th>Name</th>}
                <th>Group</th>
                <th>Instance</th>
                {resources && <th>Resource</th>}
                <th className={styles.num}>Size</th>
              </tr>
            </thead>
            <tbody>
              {top > 0 && <tr aria-hidden="true" style={{ height: top }} />}
              {items.map((v) => {
                const e = rows[v.index];
                return (
                  <tr
                    key={v.key}
                    data-index={v.index}
                    aria-rowindex={v.index + 2}
                    aria-selected={e.idx === selected}
                    className={styles.row}
                  >
                    <td className={styles.type}>{e.type_name}</td>
                    {named && (
                      <td title={e.name ?? undefined}>
                        <span className={styles.name}>{e.name}</span>
                      </td>
                    )}
                    <td className={styles.code}>{hex(e.group)}</td>
                    <td className={styles.code}>{hex(e.instance)}</td>
                    {resources && <td className={styles.code}>{e.resource ? hex(e.resource) : ""}</td>}
                    <td className={styles.num}>{e.size === null ? "Unreadable" : n(e.size)}</td>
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
