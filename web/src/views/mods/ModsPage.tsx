// The installed mods, toward the compatibility goal: the game folder's mods, then every user package in load order
// with what it adds, what it overrides in the game and what it shares with other mods, and for one package each of
// those keys, which copy the game uses and a comparison with the copy beneath.
import { useRef } from "react";
import { useGameMods, useMods } from "../../lib/queries";
import { navigate } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { ConflictList } from "./ConflictList";
import { inFolder, LOOSE, modName } from "./mods";
import styles from "./ModsPage.module.css";
import { Note, QueryState } from "../../ui/Note";
import { ModDetailView } from "./ModDetail";
import { ModList } from "./ModList";
import { GameModList } from "./GameModList";

const SHOW = [
  ["packages", "Packages"],
  ["conflicts", "Conflicts"],
] as const;

export function ModsPage({
  path,
  show,
  group,
  folder,
  only,
}: {
  path?: string;
  show?: "conflicts";
  group?: string;
  folder?: string;
  only?: "game";
}) {
  const mods = useMods();
  const packages = mods.data?.packages ?? [];
  const byPath = new Map(packages.map((p) => [p.path, p]));
  const nameOf = (p: string) => modName(byPath.get(p)?.rel ?? p);
  const mod = path ? byPath.get(path) : undefined;
  const game = useGameMods().data?.groups ?? [];
  const list = !path && !show;
  const shown = folder ? packages.filter((p) => inFolder(p, folder)) : packages;
  const scroller = useRef<HTMLDivElement>(null);
  return (
    <div className={styles.view}>
      <LocationBar
        crumbs={[
          { name: "Mods", onClick: path || folder || only ? () => navigate({ view: "mods" }) : undefined },
          ...(path ? [{ name: nameOf(path) }] : []),
          ...(folder ? [{ name: folder === LOOSE ? "Not in a folder" : folder }] : []),
          ...(only ? [{ name: "In the game folder" }] : []),
        ]}
      >
        {!path && !folder && !only && (
          <Segmented
            label="Show"
            options={SHOW}
            value={show ?? "packages"}
            onChange={(v) => navigate(v === "conflicts" ? { view: "mods", show: "conflicts" } : { view: "mods" })}
          />
        )}
      </LocationBar>
      <div ref={scroller} className={styles.scroller}>
        <QueryState query={mods} loading="Reading every mod" className={styles.note} />
        {list && !folder && game.length > 0 && <GameModList groups={game} />}
        {mods.data && !only && !shown.length && (
          <Note className={styles.note}>
            {folder ? "No mods in this folder." : game.length ? "No mods in Downloads." : "No mods installed."}
          </Note>
        )}
        {mods.data && list && !only && shown.length > 0 && game.length > 0 && !folder && (
          <section aria-label="In Downloads">
            <h2 className={styles.partHead}>In Downloads</h2>
            <ModList packages={shown} scrollParent={scroller} />
          </section>
        )}
        {mods.data && list && !only && shown.length > 0 && (!game.length || folder) && (
          <ModList packages={shown} scrollParent={scroller} />
        )}
        {mods.data && !path && show === "conflicts" && <ConflictList nameOf={nameOf} group={group} />}
        {path && mods.data && !mod && <Note className={styles.note}>No mod at {path}</Note>}
        {mod && <ModDetailView mod={mod} nameOf={nameOf} />}
      </div>
    </div>
  );
}
