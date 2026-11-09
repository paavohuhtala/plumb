// A package: where it is, what it is to the game, its resources by type and what the mod does, for user content and
// for game packages that aren't Maxis's.
// The resources list is virtualized, so a package of thousands scrolls as fast as one of ten; a click shows one in
// the inspector, a double click or Enter opens it.
import { ObjectMark } from "../../ui/ObjectMark";
import { useMemo, useState } from "react";
import type { Entry } from "../../api/Entry";
import { useEditors, usePicked } from "../../lib/editors";
import { useEntries, useGameMods, useMods, usePackages, useTypeSummary } from "../../lib/queries";
import type { Package } from "../../api/Package";
import { capital, evidenceText, gameDataText, isGameData, originText } from "../mods/gameMods";
import { navigate, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { sharedText } from "../mods/mods";
import { filterEntries, typeCounts } from "./entries";
import styles from "./PackagePage.module.css";
import { hexDigits, listCount, num } from "../../lib/format";
import { DataTable, type Column } from "../../ui/DataTable";
import { Note, QueryState } from "../../ui/Note";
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

function ModSummary({ path }: { path: string }) {
  const mods = useMods();
  const mod = mods.data?.packages.find((p) => p.path === path);
  if (!mod) return null;
  return (
    <p className={styles.mod}>
      Mod, load order {mod.position + 1}: adds {num(mod.adds)}
      {mod.overrides_game > 0 && `, over the game ${num(mod.overrides_game)}`}
      {mod.conflicts > 0 && `, ${sharedText(mod)}`}.{" "}
      <LinkButton onClick={() => navigate({ view: "mods", path })}>Open in Mods</LinkButton>
    </p>
  );
}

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
      {why && `: ${why}`}. <LinkButton onClick={() => navigate({ view: "mods" })}>Open in Mods</LinkButton>
    </p>
  );
}

/** What a package of the game's own data in the user folder is. */
function GameData({ pkg }: { pkg: Package }) {
  return <p className={styles.mod}>Game data, {gameDataText(pkg)}.</p>;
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

export function PackagePage({ tabId, path }: { tabId: string; path: string }) {
  const entries = useEntries(path);
  const packages = usePackages();
  const pkg = packages.data?.items.find((p) => p.path === path);
  const [text, setText] = useState("");
  const [type, setType] = useState("");
  const all = useMemo(() => entries.data?.items ?? [], [entries.data]);
  const types = useMemo(() => typeCounts(all), [all]);
  const rows = useMemo(() => filterEntries(all, text, type), [all, text, type]);
  const route: Route = { view: "package", path };
  const pick = useEditors((s) => s.pick);
  const selected = usePicked(tabId, route, "entry")?.entry.idx;
  const at = rows.findIndex((e) => e.idx === selected);
  const resources = all.some((e) => e.resource !== 0);
  const named = all.some((e) => e.name);
  const file = path.split("/").pop() ?? path;
  const folder = pkg ? pkg.rel.split("/").slice(0, -1).join("/") : "";

  const columns = entryColumns(named, resources);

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
        {pkg?.error && (
          <Note kind="error" className={styles.headError}>
            {pkg.error}
          </Note>
        )}
        {pkg?.layer === "user" && (isGameData(pkg) ? <GameData pkg={pkg} /> : <ModSummary path={path} />)}
        {pkg?.layer === "game" && <Provenance pkg={pkg} />}
      </div>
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
    </div>
  );
}
