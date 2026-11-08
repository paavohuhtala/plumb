// The mods in the game folder: known mods under their names, then the other packages that aren't Maxis's, each
// saying what it is with the signals behind that on hover; premade neighbourhoods as one line of counts per pack.
import type { GameModGroup } from "../../api/GameModGroup";
import { num } from "../../lib/format";
import { navigate } from "../../route";
import { capital, evidenceText, originText, packCounts } from "./gameMods";
import { modFolder, modName } from "./mods";
import styles from "./ModsPage.module.css";

export function GameModList({ groups }: { groups: GameModGroup[] }) {
  const hoods = groups.find((g) => g.kind === "neighbourhoods");
  const shown = groups.filter((g) => g.kind !== "neighbourhoods");
  const named = shown.some((g) => g.kind === "known");
  const firstOther = shown.findIndex((g) => g.kind !== "known");
  return (
    <section aria-label="In the game folder">
      <h2 className={styles.partHead}>In the game folder</h2>
      {shown.length > 0 && (
        <table className={styles.table} aria-label="Game folder packages">
          <thead>
            <tr>
              <th>Package</th>
              <th>Pack</th>
              <th className={styles.num}>Resources</th>
              <th>Origin</th>
            </tr>
          </thead>
          {shown.map((g, i) => {
            const title = g.kind === "known" ? g.name : named && i === firstOther ? "Other packages" : null;
            return (
              <tbody key={g.name ?? g.kind}>
                {title && (
                  <tr className={styles.group}>
                    <th colSpan={4} scope="rowgroup">
                      {title}
                    </th>
                  </tr>
                )}
                {g.packages.map((p) => (
                  <tr key={p.path}>
                    <td className={styles.package}>
                      <button
                        type="button"
                        className={styles.name}
                        onClick={() => navigate({ view: "package", path: p.path })}
                      >
                        {modName(p.rel)}
                      </button>
                      <div className={styles.folder}>{modFolder(p.rel)}</div>
                    </td>
                    <td className={styles.dim}>{p.pack}</td>
                    <td className={styles.num}>{num(p.entries)}</td>
                    <td title={capital(evidenceText(p, g.kind !== "known"))}>{capital(originText(p) ?? "")}</td>
                  </tr>
                ))}
              </tbody>
            );
          })}
        </table>
      )}
      {hoods && (
        <p className={styles.hoods}>
          Premade neighbourhoods with other dates:{" "}
          {packCounts(hoods.packages)
            .map(([pack, n]) => `${pack} ${num(n)}`)
            .join(", ")}
        </p>
      )}
    </section>
  );
}
