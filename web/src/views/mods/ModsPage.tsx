// The installed mods, toward the compatibility goal: the game folder's mods, then every user package in load order
// with what it adds, what it overrides in the game and what it shares with other mods, and for one package each of
// those keys, which copy the game uses and a comparison with the copy beneath.
import { useRef } from "react";
import { useGameMods, useMods } from "../../lib/queries";
import { navigate } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { ConflictList } from "./ConflictList";
import { modName } from "./mods";
import styles from "./ModsPage.module.css";
import { Note, QueryState } from "../../ui/Note";
import { ModDetailView } from "./ModDetail";
import { ModList } from "./ModList";
import { GameModList } from "./GameModList";

const SHOW = [
  ["packages", "Packages"],
  ["conflicts", "Conflicts"],
] as const;

export function ModsPage({ path, show, group }: { path?: string; show?: "conflicts"; group?: string }) {
  const mods = useMods();
  const packages = mods.data?.packages ?? [];
  const byPath = new Map(packages.map((p) => [p.path, p]));
  const nameOf = (p: string) => modName(byPath.get(p)?.rel ?? p);
  const mod = path ? byPath.get(path) : undefined;
  const game = useGameMods().data?.groups ?? [];
  const list = !path && !show;
  const scroller = useRef<HTMLDivElement>(null);
  return (
    <div className={styles.view}>
      <LocationBar
        crumbs={[
          { name: "Mods", onClick: path ? () => navigate({ view: "mods" }) : undefined },
          ...(path ? [{ name: nameOf(path) }] : []),
        ]}
      >
        {!path && (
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
        {list && game.length > 0 && <GameModList groups={game} />}
        {mods.data && !packages.length && (
          <Note className={styles.note}>{game.length ? "No mods in Downloads." : "No mods installed."}</Note>
        )}
        {mods.data && list && packages.length > 0 && game.length > 0 && (
          <section aria-label="In Downloads">
            <h2 className={styles.partHead}>In Downloads</h2>
            <ModList packages={packages} scrollParent={scroller} />
          </section>
        )}
        {mods.data && list && packages.length > 0 && !game.length && (
          <ModList packages={packages} scrollParent={scroller} />
        )}
        {mods.data && !path && show === "conflicts" && <ConflictList nameOf={nameOf} group={group} />}
        {path && mods.data && !mod && <Note className={styles.note}>No mod at {path}</Note>}
        {mod && <ModDetailView mod={mod} nameOf={nameOf} />}
      </div>
    </div>
  );
}
