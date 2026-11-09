// The first tab: the install at a glance. Where the game and the user folder are, what is indexed, how many mods
// there are and how many conflicts they have, where to start, and a way into the documentation.
import { useConflictGroups, useGameMods, useMods, usePacks, useStatus } from "../../lib/queries";
import { tally } from "../mods/conflicts";
import { LinkButton } from "../../ui/LinkButton";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import { Places, type Place } from "../../ui/Places";
import { DOCS } from "../docs/docs";
import styles from "./HomePage.module.css";
import { count, num } from "../../lib/format";
import { Note } from "../../ui/Note";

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
  const packs = usePacks();
  const mods = useMods();
  // Premade neighbourhoods with other dates aren't mods.
  const inGame = useGameMods().data?.groups.reduce(
    (n, g) => (g.kind === "neighbourhoods" ? n : n + g.packages.length),
    0,
  );
  const s = status.data;
  const game = packs.data?.filter((p) => p.layer === "game") ?? [];
  const groups = useConflictGroups().data?.groups;
  const differ = groups ? tally(groups).conflicts : null;
  const places: Place[] = [
    {
      route: { view: "catalog", path: "" },
      icon: "grid",
      name: "Catalog",
      summary: "Every object, as Buy and Build mode group them",
    },
    {
      route: { view: "mods" },
      icon: "box",
      name: "Mods",
      summary: mods.data
        ? `${num(mods.data.packages.length)} installed${inGame ? `, ${num(inGame)} in the game folder` : ""}`
        : "Installed mods",
    },
    {
      route: { view: "mods", show: "conflicts" },
      icon: "alert",
      name: "Conflicts",
      summary: differ === null ? "Where mods collide" : differ ? count(differ, "conflict") : "None",
    },
  ];
  return (
    <div className={styles.view}>
      <div className={styles.page}>
        <header className={styles.hero}>
          <h2>Your game</h2>
          {s && <div className={styles.dim}>{s.game_dir}</div>}
        </header>
        {(status.error ?? packs.error) && <Note kind="error">{(status.error ?? packs.error)!.message}</Note>}
        {s && (
          <dl className={styles.facts}>
            <Fact term="Packs">{num(game.length)}</Fact>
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
          <Places places={places} />
        </section>
        <section className={styles.sect} aria-label="Documentation">
          <Label as="h3">Documentation</Label>
          <Places places={DOCS} />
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
                    <td>
                      <LinkButton onClick={() => navigate({ view: "pack", code: p.code })}>{p.name}</LinkButton>
                    </td>
                    <td className={styles.num}>{num(p.live)}</td>
                    <td className={`${styles.num} ${styles.dim}`}>{p.history ? num(p.history) : ""}</td>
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
