// Every mod in load order, filtered by what it does; a row opens its page.
import { useState } from "react";
import type { ModPackage } from "../../api/ModPackage";
import { navigate } from "../../route";
import { SearchField } from "../../ui/SearchField";
import { Segmented } from "../../ui/Segmented";
import { differing, filterMods, modFolder, modName, sharedText, type ModFilter } from "./mods";
import styles from "./ModsPage.module.css";
import { num } from "../../lib/format";

const FILTERS = [
  ["all", "All"],
  ["conflicts", "Differ from other mods"],
  ["overrides", "Over the game"],
] as const;

const openMod = (path: string) => navigate({ view: "mods", path });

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
      <table className={styles.table} aria-label="Mods">
        <thead>
          <tr>
            <th className={styles.num}>Order</th>
            <th>Package</th>
            <th className={styles.num}>Resources</th>
            <th className={styles.num}>Adds</th>
            <th className={styles.num}>Over the game</th>
            <th className={styles.num}>Shared with mods</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((p) => (
            <tr key={p.path}>
              <td className={`${styles.num} ${styles.dim}`}>{p.position + 1}</td>
              <td>
                <button type="button" className={styles.name} onClick={() => openMod(p.path)}>
                  {modName(p.rel)}
                </button>
                <div className={styles.folder}>{modFolder(p.rel)}</div>
              </td>
              <td className={styles.num}>{num(p.entries)}</td>
              <td className={styles.num}>{num(p.adds)}</td>
              <td className={styles.num}>{p.overrides_game ? num(p.overrides_game) : ""}</td>
              <td className={`${styles.num} ${differing(p) ? "" : styles.dim}`}>{p.conflicts ? sharedText(p) : ""}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
