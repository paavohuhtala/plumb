// A Maxis pack's source page: an overview of what it holds, and its files. The packs share folders the game reads
// from the newest pack only, so a pack's earlier copies of those are kept apart from the packages the game loads.
import { useMemo, useState } from "react";
import type { Package } from "../../api/Package";
import { count, num } from "../../lib/format";
import { usePackages, usePacks } from "../../lib/queries";
import { navigate, type PackTab } from "../../route";
import { DataTable, type Column } from "../../ui/DataTable";
import { LinkButton } from "../../ui/LinkButton";
import { LocationBar } from "../../ui/LocationBar";
import { Note, QueryState } from "../../ui/Note";
import { SearchField } from "../../ui/SearchField";
import { Segmented } from "../../ui/Segmented";
import { originText } from "../mods/gameMods";
import styles from "./PackPage.module.css";

type View = "overview" | PackTab;

const VIEWS = [
  ["overview", "Overview"],
  ["files", "Files"],
] as const;

/** What a package is to the game, when it isn't loaded. */
const ROLE: Record<string, string> = {
  history: "Earlier copy",
  locale: "Translation",
  template: "Template",
  save: "Save",
};

const fileColumns: Column<Package>[] = [
  {
    id: "file",
    header: "File",
    cellTitle: (p) => p.path,
    cell: (p) => (
      <button type="button" className={styles.name} onClick={() => navigate({ view: "package", path: p.path })}>
        {p.rel}
      </button>
    ),
  },
  { id: "role", header: "Loaded", width: 130, drop: 2, cell: (p) => ROLE[p.role] ?? "Yes" },
  { id: "origin", header: "Origin", width: 190, drop: 1, cell: (p) => originText(p) ?? "" },
  { id: "entries", header: "Resources", width: 100, numeric: true, cell: (p) => num(p.entries) },
  { id: "size", header: "Size", width: 110, drop: 3, numeric: true, cell: (p) => num(p.size) },
];

function Files({ packages }: { packages: Package[] }) {
  const [text, setText] = useState("");
  const shown = useMemo(() => {
    const q = text.trim().toLowerCase();
    return q ? packages.filter((p) => p.rel.toLowerCase().includes(q)) : packages;
  }, [packages, text]);
  return (
    <>
      <div className={styles.toolbar}>
        <SearchField label="Filter by path" value={text} onChange={setText} />
        <span className={styles.dim}>{count(shown.length, "package")}</span>
      </div>
      {shown.length === 0 && <Note className={styles.note}>No packages match.</Note>}
      {shown.length > 0 && (
        <DataTable label="Files" rows={shown} columns={fileColumns} rowKey={(p) => p.path} rowHeight={30} />
      )}
    </>
  );
}

export function PackPage({ code, tab }: { code: string; tab?: PackTab }) {
  const packs = usePacks();
  const packages = usePackages();
  const pack = packs.data?.find((p) => p.code === code && p.layer === "game");
  const own = useMemo(
    () => (packages.data?.items ?? []).filter((p) => p.layer === "game" && p.pack === code),
    [packages.data, code],
  );
  const added = own.filter((p) => p.provenance && p.provenance !== "maxis").length;
  const view: View = tab ?? "overview";
  const show = (v: View) => navigate(v === "overview" ? { view: "pack", code } : { view: "pack", code, tab: v });
  return (
    <div className={styles.view}>
      <LocationBar crumbs={[{ name: "Maxis" }, { name: pack?.name ?? code }]}>
        <Segmented label="View" options={VIEWS} value={view} onChange={show} />
      </LocationBar>
      <QueryState query={packs} className={styles.note} />
      {packs.data && !pack && <Note className={styles.note}>No pack {code} in this install.</Note>}
      {pack && view === "files" && (
        <>
          <QueryState query={packages} className={styles.note} />
          {packages.data && <Files packages={own} />}
        </>
      )}
      {pack && view === "overview" && (
        <div className={styles.scroller}>
          <div className={styles.page}>
            <header className={styles.head}>
              <h2>{pack.name}</h2>
              <div className={styles.dim}>{pack.code}</div>
            </header>
            <dl className={styles.facts}>
              <div>
                <dt>Packages</dt>
                <dd>{num(pack.live)}</dd>
              </div>
              <div>
                <dt>Resources</dt>
                <dd>{num(pack.entries)}</dd>
              </div>
              {pack.history > 0 && (
                <div>
                  <dt>Earlier copies</dt>
                  <dd>{num(pack.history)}</dd>
                </div>
              )}
              {pack.locale > 0 && (
                <div>
                  <dt>Translations</dt>
                  <dd>{num(pack.locale)}</dd>
                </div>
              )}
              {pack.template > 0 && (
                <div>
                  <dt>Templates</dt>
                  <dd>{num(pack.template)}</dd>
                </div>
              )}
            </dl>
            {added > 0 && (
              <p>
                {count(added, "package")} in its folder {added === 1 ? "isn't" : "aren't"} Maxis's.{" "}
                <LinkButton onClick={() => navigate({ view: "mods", only: "game" })}>
                  Mods in the game folder
                </LinkButton>
              </p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
