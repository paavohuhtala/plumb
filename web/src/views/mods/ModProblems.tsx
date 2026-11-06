// Problems for a focused Mods tab: the keys mods differ on, for one mod or across them all, each opening a
// comparison of the copy the game uses with the one it hides. Identical copies change nothing and aren't problems.
import { useConflicts, useModDetail, useMods } from "../../lib/queries";
import { navigate, type Route } from "../../route";
import { Icon } from "../../ui/Icon";
import { keyStatus, modName } from "./mods";
import styles from "../tree/Problems.module.css";

type ModProblem = { key: string; label: string; detail: string; compare: Route | null };

/** The problems once they are loaded, or why they couldn't be. */
export type ModProblemState = { items?: ModProblem[]; error?: Error };

/** The problems of the mod at `path`, or of all mods without one; none while `route` isn't a Mods tab. */
export function useModProblems(route: Route | undefined): ModProblemState | undefined {
  const mods = route?.view === "mods";
  const path = mods ? route.path : undefined;
  const all = useMods();
  const detail = useModDetail(path ?? "", !!path);
  const conflicts = useConflicts(mods && !path);
  if (!mods) return undefined;
  const byPath = new Map(all.data?.packages.map((p) => [p.path, p]) ?? []);
  const nameOf = (p: string) => modName(byPath.get(p)?.rel ?? p);
  const error = (path ? detail.error : conflicts.error) ?? undefined;
  if (error) return { error };
  if (path)
    return {
      items: detail.data?.conflicts
        .filter((k) => !k.same_as_beneath)
        .map((k) => ({
          key: k.key,
          label: k.name ?? k.key.replace(/^plumb:/, ""),
          detail: keyStatus(k, nameOf),
          compare:
            k.beneath?.hash && k.hash
              ? { view: "diff", a: `${k.key}@${k.beneath.hash}`, b: `${k.key}@${k.hash}` }
              : null,
        })),
    };
  return {
    items: conflicts.data?.items
      .filter((c) => !c.identical)
      .map((c) => {
        const [winner, ...hidden] = c.copies;
        return {
          key: c.key,
          label: c.name ?? c.key.replace(/^plumb:/, ""),
          detail: `${nameOf(winner.package)} hides ${hidden.map((h) => nameOf(h.package)).join(", ")}`,
          compare:
            winner.hash && hidden[0]?.hash
              ? { view: "diff", a: `${c.key}@${hidden[0].hash}`, b: `${c.key}@${winner.hash}` }
              : null,
        };
      }),
  };
}

export const modProblemText = (items: ModProblem[]) =>
  items.length
    ? `${items.length.toLocaleString("en-US")} ${items.length === 1 ? "conflict" : "conflicts"}`
    : "No conflicts";

export function ModProblems({ state }: { state: ModProblemState | undefined }) {
  const items = state?.items;
  if (state?.error)
    return (
      <p className={styles.empty} role="alert">
        {state.error.message}
      </p>
    );
  if (!items) return <p className={styles.empty}>Loading</p>;
  if (!items.length) return <p className={styles.empty}>No conflicts</p>;
  return (
    <ul className={styles.list} aria-label="Problems">
      {items.map((p) => (
        <li key={p.key} data-severity="warning">
          <Icon name="alert" size={13} />
          <button
            type="button"
            className={styles.row}
            disabled={!p.compare}
            onClick={() => p.compare && navigate(p.compare)}
          >
            {p.label}
            <span className={styles.nodes}>{p.detail}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
