// A package's page. For a mod it is the mod's source page: an overview of what it adds and puts over the game, its
// resources, and its conflicts with other mods. For a game package or the game's own data in the user folder: where
// it is, what it is to the game, and its resources.
// The resources list is virtualized, so a package of thousands scrolls as fast as one of ten; a click shows one in
// the inspector, a double click or Enter opens it.
import { ObjectMark } from "../../ui/ObjectMark";
import { useMemo, useState } from "react";
import type { Entry } from "../../api/Entry";
import { useEditors, usePicked } from "../../lib/editors";
import { useEntries, useGameMods, useMods, usePackages, usePacks, useTypeSummary } from "../../lib/queries";
import type { Package } from "../../api/Package";
import { capital, evidenceText, gameDataText, isGameData, originText } from "../mods/gameMods";
import { navigate, type PackageTab, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { modFolder, modName } from "../mods/mods";
import { ModConflicts, ModOverview } from "../mods/ModDetail";
import { filterEntries, typeCounts } from "./entries";
import styles from "./PackagePage.module.css";
import { hexDigits, listCount, num } from "../../lib/format";
import { DataTable, type Column } from "../../ui/DataTable";
import { Note, QueryState } from "../../ui/Note";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { LinkButton } from "../../ui/LinkButton";
import { TypeName } from "../../ui/TypeName";

const ROW_HEIGHT = 30;

const open = (e: Entry) => navigate({ view: "resource", key: e.key });

const ROLES: Record<string, string> = {
  history: "An earlier copy, kept for the pack history",
  locale: "Translations",
  template: "Save data templates",
  save: "A save",
};

type View = "overview" | PackageTab;

/** Where a game package that isn't Maxis's comes from, the mod it belongs to and why the index thinks so. */
function Provenance({ pkg }: { pkg: Package }) {
  const game = useGameMods();
  const origin = originText(pkg);
  if (!origin) return null;
  const group = game.data?.groups.find((g) => g.packages.some((p) => p.path === pkg.path));
  const mod = group?.kind === "known" ? group.name : null;
  const why = evidenceText(pkg, !mod);
  return (
    <p className={styles.mod}>
      {capital(origin)}
      {mod && `, part of ${mod}`}
      {why && `: ${why}`}.{" "}
      <LinkButton onClick={() => navigate({ view: "mods", only: "game" })}>Mods in the game folder</LinkButton>
    </p>
  );
}

/** A type in the filter. A native option can't hold the hover label, so it is the option's title. */
function TypeOption({ type, count }: { type: string; count: number }) {
  return (
    <option value={type} title={useTypeSummary(type)}>
      {type} ({num(count)})
    </option>
  );
}

function entryColumns(named: boolean, resources: boolean): Column<Entry>[] {
  return [
    {
      id: "type",
      header: "Type",
      width: 90,
      className: styles.type,
      cell: (e) => <TypeName name={e.type_name} />,
    },
    ...(named
      ? [
          {
            id: "name",
            header: "Name",
            cellTitle: (e: Entry) => e.name ?? undefined,
            cell: (e: Entry) => (
              <span className={styles.named}>
                {e.type_name === "OBJD" && <ObjectMark objectKey={e.key} size={20} />}
                <span className={styles.name}>{e.name}</span>
              </span>
            ),
          },
        ]
      : []),
    { id: "group", header: "Group", width: 110, drop: 2, className: styles.code, cell: (e) => hexDigits(e.group) },
    { id: "instance", header: "Instance", width: 110, className: styles.code, cell: (e) => hexDigits(e.instance) },
    ...(resources
      ? [
          {
            id: "resource",
            header: "Resource",
            width: 110,
            drop: 1,
            className: styles.code,
            cell: (e: Entry) => (e.resource ? hexDigits(e.resource) : ""),
          },
        ]
      : []),
    {
      id: "size",
      header: "Size",
      width: 100,
      drop: 3,
      numeric: true,
      cell: (e) => (e.size === null ? "Unreadable" : num(e.size)),
    },
  ];
}

/** The package's resources, filtered by text and type. */
function Resources({ tabId, route, path }: { tabId: string; route: Route; path: string }) {
  const entries = useEntries(path);
  const [text, setText] = useState("");
  const [type, setType] = useState("");
  const all = useMemo(() => entries.data?.items ?? [], [entries.data]);
  const types = useMemo(() => typeCounts(all), [all]);
  const rows = useMemo(() => filterEntries(all, text, type), [all, text, type]);
  const pick = useEditors((s) => s.pick);
  const selected = usePicked(tabId, route, "entry")?.entry.idx;
  const at = rows.findIndex((e) => e.idx === selected);
  const columns = entryColumns(
    all.some((e) => e.name),
    all.some((e) => e.resource !== 0),
  );
  return (
    <>
      <div className={styles.toolbar}>
        <SearchField className={styles.filter} label="Filter by name, type or key" value={text} onChange={setText} />
        <Select aria-label="Type" value={type} onChange={(e) => setType(e.target.value)}>
          <option value="">All types</option>
          {types.map(([t, count]) => (
            <TypeOption key={t} type={t} count={count} />
          ))}
        </Select>
        {entries.data && (
          <span className={styles.dim}>{listCount(rows.length, all.length, entries.data.total, "resource")}</span>
        )}
      </div>
      <QueryState query={entries} className={styles.note} />
      {entries.data && rows.length === 0 && <Note className={styles.note}>No resources match.</Note>}
      {rows.length > 0 && (
        <DataTable
          label="Resources"
          rows={rows}
          columns={columns}
          rowKey={(e) => String(e.idx)}
          rowHeight={ROW_HEIGHT}
          selection={{
            id: `${tabId}-entries`,
            at,
            select: (index) => pick(tabId, route, { kind: "entry", entry: rows[index] }),
            open,
          }}
        />
      )}
    </>
  );
}

export function PackagePage({ tabId, path, tab }: { tabId: string; path: string; tab?: PackageTab }) {
  const packages = usePackages();
  const packs = usePacks();
  const mods = useMods();
  const pkg = packages.data?.items.find((p) => p.path === path);
  const mod = mods.data?.packages.find((p) => p.path === path);
  const byPath = new Map(mods.data?.packages.map((p) => [p.path, p]));
  const nameOf = (p: string) => modName(byPath.get(p)?.rel ?? p);
  const file = path.split("/").pop() ?? path;
  const folder = pkg ? modFolder(pkg.rel) : "";
  const views: (readonly [View, string])[] = [
    ["overview", "Overview"],
    ["resources", "Resources"],
    ...(mod ? [["conflicts", "Conflicts"] as const] : []),
  ];
  const view: View = tab === "conflicts" && !mod ? "overview" : (tab ?? "overview");
  const route: Route = tab ? { view: "package", path, tab } : { view: "package", path };
  const show = (v: View) => navigate(v === "overview" ? { view: "package", path } : { view: "package", path, tab: v });
  const pack = pkg?.layer === "game" ? packs.data?.find((p) => p.code === pkg.pack && p.layer === "game") : undefined;

  const crumbs = !pkg
    ? [{ name: "Package" }, { name: file }]
    : mod
      ? [
          { name: "Mods", onClick: () => navigate({ view: "mods" }) },
          ...(folder ? [{ name: folder, onClick: () => navigate({ view: "mods", folder }) }] : []),
          { name: modName(file) },
        ]
      : [
          pkg.layer === "game"
            ? { name: pack?.name ?? pkg.pack, onClick: () => navigate({ view: "pack", code: pkg.pack }) }
            : { name: isGameData(pkg) ? "Game data" : "User content" },
          ...(folder ? [{ name: folder }] : []),
          { name: file },
        ];

  return (
    <div className={styles.view}>
      <LocationBar crumbs={crumbs}>
        <Segmented label="View" options={views} value={view} onChange={show} />
      </LocationBar>
      {view === "resources" && <Resources tabId={tabId} route={route} path={path} />}
      {view !== "resources" && (
        <div className={styles.scroller}>
          {view === "overview" && (
            <div className={styles.head}>
              <h2>{mod ? modName(file) : file.replace(/\.package$/i, "")}</h2>
              <div className={styles.dim} title={path}>
                {mod ? `${folder || "User folder"}, load order ${mod.position + 1}` : path}
              </div>
              {pkg && ROLES[pkg.role] && <div className={styles.dim}>{ROLES[pkg.role]}</div>}
              {pkg?.error && (
                <Note kind="error" className={styles.headError}>
                  {pkg.error}
                </Note>
              )}
              {pkg && isGameData(pkg) && <p className={styles.mod}>Game data, {gameDataText(pkg)}.</p>}
              {pkg?.layer === "game" && <Provenance pkg={pkg} />}
              {pkg && !mod && (
                <dl className={styles.facts}>
                  <div>
                    <dt>Resources</dt>
                    <dd>{num(pkg.entries)}</dd>
                  </div>
                  <div>
                    <dt>Size</dt>
                    <dd>{num(pkg.size)} bytes</dd>
                  </div>
                </dl>
              )}
            </div>
          )}
          {view === "overview" && mod && <ModOverview mod={mod} nameOf={nameOf} />}
          {view === "conflicts" && mod && <ModConflicts mod={mod} nameOf={nameOf} />}
        </div>
      )}
    </div>
  );
}
