// The installed mods, toward the compatibility goal: every user package in load order with what it adds, what it
// overrides in the game and what it shares with other mods, and for one package each of those keys, which copy the
// game uses and a comparison with the copy beneath.
import { useMods } from "../../lib/queries";
import { navigate } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { ConflictList } from "./ConflictList";
import { modName } from "./mods";
import styles from "./ModsPage.module.css";
import { Note, QueryState } from "../../ui/Note";
import { ModDetailView } from "./ModDetail";
import { ModList } from "./ModList";

const SHOW = [
  ["packages", "Packages"],
  ["conflicts", "Conflicts"],
] as const;

export function ModsPage({ path, show }: { path?: string; show?: "conflicts" }) {
  const mods = useMods();
  const packages = mods.data?.packages ?? [];
  const byPath = new Map(packages.map((p) => [p.path, p]));
  const nameOf = (p: string) => modName(byPath.get(p)?.rel ?? p);
  const mod = path ? byPath.get(path) : undefined;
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
      <div className={styles.scroller}>
        <QueryState query={mods} loading="Reading every mod" className={styles.note} />
        {mods.data && !packages.length && <Note className={styles.note}>No mods installed.</Note>}
        {mods.data && !path && !show && packages.length > 0 && <ModList packages={packages} />}
        {mods.data && !path && show === "conflicts" && <ConflictList nameOf={nameOf} />}
        {path && mods.data && !mod && <Note className={styles.note}>No mod at {path}</Note>}
        {mod && <ModDetailView mod={mod} nameOf={nameOf} />}
      </div>
    </div>
  );
}
