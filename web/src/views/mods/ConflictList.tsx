// The keys installed mods collide on: which mod's copy the game uses and which it hides. Keys whose copies are all
// identical change nothing and stay hidden until asked for; the rest compare the copy in use with the one it hides.
import { useState } from "react";
import { useConflicts } from "../../lib/queries";
import { navigate } from "../../route";
import styles from "./ModsPage.module.css";

const n = (x: number) => x.toLocaleString("en-US");

/** How many of the mods whose copies are hidden a row names. */
const HIDDEN_SHOWN = 3;

export function ConflictList({ nameOf }: { nameOf: (path: string) => string }) {
  const conflicts = useConflicts();
  const [identical, setIdentical] = useState(false);
  if (conflicts.isPending) return <p className={styles.note}>Reading every mod</p>;
  if (conflicts.error) return <p className={styles.error}>{conflicts.error.message}</p>;
  const c = conflicts.data;
  const shown = identical ? c.items : c.items.filter((k) => !k.identical);
  const total = c.items.length + c.more;
  return (
    <>
      <div className={styles.controls}>
        <span>
          {n(total - c.identical)} {total - c.identical === 1 ? "key differs" : "keys differ"} between mods
        </span>
        <label className={styles.check}>
          <input type="checkbox" checked={identical} onChange={(e) => setIdentical(e.target.checked)} />
          Show {n(c.identical)} with identical copies
        </label>
      </div>
      {shown.length === 0 && <p className={styles.note}>No mods differ on a shared key.</p>}
      {shown.length > 0 && (
        <table className={styles.table} aria-label="Conflicts">
          <thead>
            <tr>
              <th>Resource</th>
              <th>Type</th>
              <th>In use</th>
              <th>Hidden</th>
              <th aria-label="Compare" />
            </tr>
          </thead>
          <tbody>
            {shown.map((k) => {
              const [winner, ...hidden] = k.copies;
              return (
                <tr key={k.key} data-harmless={k.identical || undefined}>
                  <td>
                    <button
                      type="button"
                      className={styles.name}
                      onClick={() => navigate({ view: "resource", key: k.key })}
                    >
                      {k.name ?? k.key.replace(/^plumb:/, "")}
                    </button>
                    {k.overrides_game && <div className={styles.folder}>Also in the game</div>}
                  </td>
                  <td className={styles.type}>{k.type_name}</td>
                  <td>
                    {winner && (
                      <button
                        type="button"
                        className={styles.name}
                        onClick={() => navigate({ view: "mods", path: winner.package })}
                      >
                        {nameOf(winner.package)}
                      </button>
                    )}
                  </td>
                  <td>
                    {hidden.slice(0, HIDDEN_SHOWN).map((h, i) => (
                      <span key={h.package}>
                        {i > 0 && ", "}
                        <button
                          type="button"
                          className={styles.name}
                          onClick={() => navigate({ view: "mods", path: h.package })}
                        >
                          {nameOf(h.package)}
                        </button>
                      </span>
                    ))}
                    {hidden.length > HIDDEN_SHOWN && (
                      <span className={styles.dim}> and {n(hidden.length - HIDDEN_SHOWN)} more</span>
                    )}
                  </td>
                  <td className={styles.act}>
                    {!k.identical && winner?.hash && hidden[0]?.hash && (
                      <button
                        type="button"
                        className={styles.link}
                        onClick={() =>
                          navigate({ view: "diff", a: `${k.key}@${hidden[0].hash}`, b: `${k.key}@${winner.hash}` })
                        }
                      >
                        Compare
                      </button>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {c.more > 0 && <p className={styles.note}>And {n(c.more)} more</p>}
    </>
  );
}
