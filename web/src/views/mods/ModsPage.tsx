// The installed mods, toward the compatibility goal: every user package in load order with what it adds, what it
// overrides in the game and what it shares with other mods, and for one package each of those keys, which copy the
// game uses and a comparison with the copy beneath.
import { useState } from "react";
import type { ModKey } from "../../api/ModKey";
import type { ModPackage } from "../../api/ModPackage";
import { useModDetail, useMods } from "../../lib/queries";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { Segmented } from "../../ui/Segmented";
import { ConflictList } from "./ConflictList";
import { differing, filterMods, keyStatus, modFolder, modName, sharedText, type ModFilter } from "./mods";
import styles from "./ModsPage.module.css";
import { bareKey } from "../../lib/keys";
import { count, num } from "../../lib/format";
import { compareRoute } from "../diff/side";
import { Note, QueryState } from "../../ui/Note";

const FILTERS = [
  ["all", "All"],
  ["conflicts", "Differ from other mods"],
  ["overrides", "Over the game"],
] as const;

const openMod = (path: string) => navigate({ view: "mods", path });

function ModList({ packages }: { packages: ModPackage[] }) {
  const [text, setText] = useState("");
  const [filter, setFilter] = useState<ModFilter>("all");
  const shown = filterMods(packages, text, filter);
  return (
    <>
      <div className={styles.controls}>
        <SearchField label="Filter by name or folder" value={text} onChange={setText} />
        <Segmented label="Show" options={FILTERS} value={filter} onChange={setFilter} />
        <span className={styles.dim}>
          {shown.length === packages.length
            ? `${num(packages.length)} packages`
            : `${num(shown.length)} of ${num(packages.length)}`}
        </span>
      </div>
      <table className={styles.table} aria-label="Mods">
        <thead>
          <tr>
            <th className={styles.num}>Order</th>
            <th>Package</th>
            <th className={styles.num}>Resources</th>
            <th className={styles.num}>Adds</th>
            <th className={styles.num}>Over the game</th>
            <th className={styles.num}>Shared with mods</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((p) => (
            <tr key={p.path}>
              <td className={`${styles.num} ${styles.dim}`}>{p.position + 1}</td>
              <td>
                <button type="button" className={styles.name} onClick={() => openMod(p.path)}>
                  {modName(p.rel)}
                </button>
                <div className={styles.folder}>{modFolder(p.rel)}</div>
              </td>
              <td className={styles.num}>{num(p.entries)}</td>
              <td className={styles.num}>{num(p.adds)}</td>
              <td className={styles.num}>{p.overrides_game ? num(p.overrides_game) : ""}</td>
              <td className={`${styles.num} ${differing(p) ? "" : styles.dim}`}>{p.conflicts ? sharedText(p) : ""}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}

function Keys({
  title,
  keys,
  more,
  nameOf,
}: {
  title: string;
  keys: ModKey[];
  more: number;
  nameOf: (p: string) => string;
}) {
  // Keys identical to the copy beneath change nothing; they show on request where there are any.
  const identical = keys.filter((k) => k.same_as_beneath).length;
  const [differsOnly, setDiffersOnly] = useState(true);
  const shown = differsOnly ? keys.filter((k) => !k.same_as_beneath) : keys;
  if (!keys.length) return null;
  return (
    <section className={styles.sect} aria-label={title}>
      <div className={styles.sectHead}>
        <Label as="h3">{title}</Label>
        {identical > 0 && (
          <label className={styles.check}>
            <input type="checkbox" checked={!differsOnly} onChange={(e) => setDiffersOnly(!e.target.checked)} />
            Show {num(identical)} identical to the copy beneath
          </label>
        )}
      </div>
      {shown.length === 0 && <p className={styles.dim}>Every copy is identical to the one beneath.</p>}
      <table className={styles.table}>
        <tbody>
          {shown.map((k) => {
            const compare = k.same_as_beneath ? null : compareRoute(k.key, k.beneath?.hash, k.hash);
            return (
              <tr key={k.key} data-harmless={k.same_as_beneath || undefined}>
                <td>
                  <button
                    type="button"
                    className={styles.name}
                    onClick={() => navigate({ view: "resource", key: k.key })}
                  >
                    {k.name ?? bareKey(k.key)}
                  </button>
                </td>
                <td className={styles.type}>{k.type_name}</td>
                <td className={styles.dim}>{title === "Adds" ? "" : keyStatus(k, nameOf)}</td>
                <td className={styles.act}>
                  {compare && (
                    <button type="button" className={styles.link} onClick={() => navigate(compare)}>
                      Compare
                    </button>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {more > 0 && <p className={styles.dim}>And {num(more)} more</p>}
    </section>
  );
}

/** How many of the mods a package shares keys with show before a button shows the rest. */
const WITH_SHOWN = 10;

function ModDetailView({ mod, nameOf }: { mod: ModPackage; nameOf: (p: string) => string }) {
  const detail = useModDetail(mod.path);
  const d = detail.data;
  const [allWith, setAllWith] = useState(false);
  const withShown = allWith ? mod.with : mod.with.slice(0, WITH_SHOWN);
  return (
    <div className={styles.detail}>
      <header className={styles.hero}>
        <h2>{modName(mod.rel)}</h2>
        <div className={styles.dim}>
          {modFolder(mod.rel) || "User folder"}, load order {mod.position + 1}
        </div>
      </header>
      <dl className={styles.facts}>
        <div>
          <dt>Resources</dt>
          <dd>{num(mod.entries)}</dd>
        </div>
        <div>
          <dt>Adds</dt>
          <dd>{num(mod.adds)}</dd>
        </div>
        <div>
          <dt>Over the game</dt>
          <dd>{num(mod.overrides_game)}</dd>
        </div>
        <div>
          <dt>Shared with mods</dt>
          <dd>
            {mod.conflicts ? sharedText(mod) : "None"}
            {mod.conflicts > 0 && <span className={styles.dim}>, wins {num(mod.wins)}</span>}
          </dd>
        </div>
      </dl>
      {mod.types.length > 0 && (
        <p className={styles.types}>{mod.types.map((t) => `${t.type_name} ${num(t.count)}`).join(", ")}</p>
      )}
      {mod.with.length > 0 && (
        <section className={styles.sect} aria-label="Shares keys with">
          <Label as="h3">Shares keys with</Label>
          <ul className={styles.with}>
            {withShown.map((w) => (
              <li key={w.path}>
                <button type="button" className={styles.name} onClick={() => openMod(w.path)}>
                  {nameOf(w.path)}
                </button>
                <span className={styles.dim}>
                  {count(w.keys, "key")}, wins {num(w.wins)}
                </span>
              </li>
            ))}
          </ul>
          {withShown.length < mod.with.length && (
            <button type="button" className={styles.more} onClick={() => setAllWith(true)}>
              {num(mod.with.length - withShown.length)} more
            </button>
          )}
        </section>
      )}
      {detail.error && (
        <Note kind="error" className={styles.note}>
          {detail.error.message}
        </Note>
      )}
      {d && (
        <>
          <Keys title="Shared with other mods" keys={d.conflicts} more={d.more.conflicts} nameOf={nameOf} />
          <Keys title="Over the game" keys={d.overrides_game} more={d.more.overrides_game} nameOf={nameOf} />
          <Keys title="Adds" keys={d.adds} more={d.more.adds} nameOf={nameOf} />
        </>
      )}
    </div>
  );
}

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
