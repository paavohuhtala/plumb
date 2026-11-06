// The Browser's Mods: the installed mods, opened as one list in load order, and the mods whose shared keys differ
// most from other mods' copies, the likeliest to conflict.
import { useEditors } from "../lib/editors";
import { useMods } from "../lib/queries";
import { navigate } from "../route";
import { differing, modName, sharedText } from "../views/mods/mods";
import styles from "../ui/Tree.module.css";
import { num } from "../lib/format";
import { QueryState } from "../ui/Note";

/** How many of the mods whose keys differ the Browser lists. */
const SHOWN = 8;

export function ModsRow() {
  const mods = useMods();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "mods" ? (route.path ?? "") : undefined;
  if (mods.isPending || mods.error)
    return <QueryState query={mods} loading="Reading every mod" className={styles.note} />;
  // The mods with the most keys that differ from another mod's copy, among those that don't win them all.
  const shared = mods.data.packages
    .filter((p) => differing(p) > 0 && p.conflicts > p.wins)
    .toSorted((a, b) => differing(b) - differing(a))
    .slice(0, SHOWN);
  return (
    <div className={styles.tree}>
      <ul className={styles.list}>
        <li>
          <div className={styles.split}>
            <span className={styles.expander} />
            <button
              type="button"
              className={styles.row}
              aria-current={current === "" || undefined}
              onClick={() => navigate({ view: "mods" })}
            >
              <span className={styles.name}>All mods</span>
              <span className={styles.count}>{num(mods.data.packages.length)}</span>
            </button>
          </div>
        </li>
        {shared.map((p) => (
          <li key={p.path}>
            <div className={styles.split} style={{ paddingLeft: 12 }}>
              <span className={styles.expander} />
              <button
                type="button"
                className={styles.row}
                aria-current={current === p.path || undefined}
                title={sharedText(p)}
                onClick={() => navigate({ view: "mods", path: p.path })}
              >
                <span className={styles.name}>{modName(p.rel)}</span>
                <span className={styles.count}>{differing(p).toLocaleString("en-US")}</span>
              </button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
