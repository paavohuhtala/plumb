// The first tab: the install at a glance. Where the game and the user folder are, what is indexed, how many mods
// there are and how many keys they differ on, and where to start.
import { useQuery } from "@tanstack/react-query";
import type { Pack } from "../../api/Pack";
import { get } from "../../client";
import { useConflicts, useMods, useStatus } from "../../lib/queries";
import { navigate, type Route } from "../../route";
import { Icon, type IconName } from "../../ui/Icon";
import { Label } from "../../ui/Label";
import styles from "./HomePage.module.css";

const n = (x: number) => x.toLocaleString("en-US");
const count = (x: number, one: string) => `${n(x)} ${one}${x === 1 ? "" : "s"}`;

function Fact({ term, children }: { term: string; children: React.ReactNode }) {
  return (
    <div>
      <dt>{term}</dt>
      <dd>{children}</dd>
    </div>
  );
}

export function HomePage() {
  const status = useStatus();
  const packs = useQuery({ queryKey: ["packs"], queryFn: () => get<Pack[]>("packs") });
  const mods = useMods();
  const conflicts = useConflicts();
  const s = status.data;
  const game = packs.data?.filter((p) => p.layer === "game") ?? [];
  const differ = conflicts.data ? conflicts.data.items.length + conflicts.data.more - conflicts.data.identical : null;
  const places: [Route, IconName, string, string][] = [
    [{ view: "catalog", path: "" }, "grid", "Catalog", "Every object, as Buy and Build mode group them"],
    [{ view: "mods" }, "box", "Mods", mods.data ? `${n(mods.data.packages.length)} installed` : "Installed mods"],
    [
      { view: "mods", show: "conflicts" },
      "alert",
      "Conflicts",
      differ === null
        ? "Keys mods differ on"
        : differ
          ? `${n(differ)} ${differ === 1 ? "key differs" : "keys differ"} between mods`
          : "None",
    ],
    [{ view: "lua" }, "cmd", "Lua API", "The game's Lua functions"],
  ];
  return (
    <div className={styles.view}>
      <div className={styles.page}>
        <header className={styles.hero}>
          <h2>Your game</h2>
          {s && <div className={styles.dim}>{s.game_dir}</div>}
        </header>
        {(status.error ?? packs.error) && <p className={styles.error}>{(status.error ?? packs.error)!.message}</p>}
        {s && (
          <dl className={styles.facts}>
            <Fact term="Packs">{n(game.length)}</Fact>
            <Fact term="Game">
              {count(s.game_index.packages, "package")}, {count(s.game_index.entries, "resource")}
            </Fact>
            <Fact term="User content">
              {s.user_index
                ? `${count(s.user_index.packages, "package")}, ${count(s.user_index.entries, "resource")}`
                : s.user_dir
                  ? "Not indexed yet"
                  : "No user folder"}
            </Fact>
            <Fact term="Index">{s.indexing ? "Updating" : "Up to date"}</Fact>
          </dl>
        )}
        <section className={styles.sect} aria-label="Start here">
          <Label as="h3">Start here</Label>
          <div className={styles.places}>
            {places.map(([route, icon, name, summary]) => (
              <button key={name} type="button" className={styles.place} onClick={() => navigate(route)}>
                <Icon name={icon} size={16} />
                <span className={styles.placeName}>{name}</span>
                <span className={styles.dim}>{summary}</span>
              </button>
            ))}
          </div>
        </section>
        {game.length > 0 && (
          <section className={styles.sect} aria-label="Packs">
            <Label as="h3">Packs</Label>
            <table className={styles.table}>
              <thead>
                <tr>
                  <th>Pack</th>
                  <th className={styles.num}>Packages</th>
                  <th className={styles.num}>Earlier copies</th>
                </tr>
              </thead>
              <tbody>
                {game.map((p) => (
                  <tr key={p.code}>
                    <td>{p.code}</td>
                    <td className={styles.num}>{n(p.live)}</td>
                    <td className={`${styles.num} ${styles.dim}`}>{p.history ? n(p.history) : ""}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        )}
        {s && <p className={styles.version}>plumb {s.version}</p>}
      </div>
    </div>
  );
}
