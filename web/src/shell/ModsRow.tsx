// The Browser's Mods: the installed mods, opened as one list in load order, and the mods that share keys with
// others, the likeliest to conflict.
import { useEditors } from "../lib/editors";
import { useMods } from "../lib/queries";
import { navigate } from "../route";
import { modName } from "../views/mods/mods";
import styles from "../ui/Tree.module.css";

/** How many of the mods that share keys the Browser lists before the list itself. */
const SHOWN = 8;

export function ModsRow() {
  const mods = useMods();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "mods" ? (route.path ?? "") : undefined;
  if (mods.isPending) return <p className={styles.note}>Reading every mod</p>;
  if (mods.error) return <p className={styles.error}>{mods.error.message}</p>;
  const shared = mods.data.packages
    .filter((p) => p.conflicts > p.wins)
    .toSorted((a, b) => b.conflicts - b.wins - (a.conflicts - a.wins))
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
              <span className={styles.count}>{mods.data.packages.length.toLocaleString("en-US")}</span>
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
                title={`${p.conflicts - p.wins} of its keys lose to other mods`}
                onClick={() => navigate({ view: "mods", path: p.path })}
              >
                <span className={styles.name}>{modName(p.rel)}</span>
                <span className={styles.count}>{(p.conflicts - p.wins).toLocaleString("en-US")}</span>
              </button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
