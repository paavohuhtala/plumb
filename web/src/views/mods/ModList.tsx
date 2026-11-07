// Every mod in load order, filtered by what it does; a row opens its page.
import { useState } from "react";
import type { ModPackage } from "../../api/ModPackage";
import { navigate } from "../../route";
import { SearchField } from "../../ui/SearchField";
import { Segmented } from "../../ui/Segmented";
import { differing, filterMods, modFolder, modName, sharedText, type ModFilter } from "./mods";
import styles from "./ModsPage.module.css";
import { num } from "../../lib/format";
import { DataTable, type Column } from "../../ui/DataTable";

const FILTERS = [
  ["all", "All"],
  ["conflicts", "Differ from other mods"],
  ["overrides", "Over the game"],
] as const;

const openMod = (path: string) => navigate({ view: "mods", path });

const COLUMNS: Column<ModPackage>[] = [
  { id: "order", header: "Order", width: 70, numeric: true, className: styles.dim, cell: (p) => p.position + 1 },
  {
    id: "package",
    header: "Package",
    cell: (p) => (
      <>
        <button type="button" className={styles.name} onClick={() => openMod(p.path)}>
          {modName(p.rel)}
        </button>
        <div className={styles.folder}>{modFolder(p.rel)}</div>
      </>
    ),
  },
  { id: "entries", header: "Resources", width: 100, numeric: true, cell: (p) => num(p.entries) },
  { id: "adds", header: "Adds", width: 90, numeric: true, cell: (p) => num(p.adds) },
  {
    id: "over",
    header: "Over the game",
    width: 120,
    numeric: true,
    cell: (p) => (p.overrides_game ? num(p.overrides_game) : ""),
  },
  {
    id: "shared",
    header: "Shared with mods",
    width: 200,
    numeric: true,
    cell: (p) => <span className={differing(p) ? undefined : styles.dim}>{p.conflicts ? sharedText(p) : ""}</span>,
  },
];

export function ModList({ packages }: { packages: ModPackage[] }) {
  const [text, setText] = useState("");
  const [filter, setFilter] = useState<ModFilter>("all");
  const shown = filterMods(packages, text, filter);
  return (
    <>
      <div className={styles.controls}>
        <SearchField label="Filter by name or folder" value={text} onChange={setText} />
        <Segmented label="Show" options={FILTERS} value={filter} onChange={setFilter} />
        <span className={styles.dim}>
          {shown.length === packages.length
            ? `${num(packages.length)} packages`
            : `${num(shown.length)} of ${num(packages.length)}`}
        </span>
      </div>
      <DataTable
        label="Mods"
        rows={shown}
        columns={COLUMNS}
        rowKey={(p) => p.path}
        rowHeight={44}
        maxHeight="70vh"
        wrap
      />
    </>
  );
}
