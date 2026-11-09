// Problems for a focused Mods tab or mod page: each group of mods that conflict, and each patch whose base loads after
// it, so it has no effect. For one mod, the groups it is in; across all of them, every group. A row opens its group in the
// Conflicts view. A patch that works is intended and isn't a problem.
import type { ConflictGroup } from "../../api/ConflictGroup";
import { count } from "../../lib/format";
import { useConflictGroups, useMods } from "../../lib/queries";
import { navigate, type Route } from "../../route";
import { Icon } from "../../ui/Icon";
import { Note } from "../../ui/Note";
import {
  categoryCounts,
  categoryName,
  conflictsText,
  groupId,
  groupLabel,
  modsLabel,
  patchText,
  resourcesText,
  tally,
} from "../mods/conflicts";
import { modName } from "../mods/mods";
import styles from "./Problems.module.css";

type ModProblem = { key: string; label: string; detail: string; open: Route };

/** The problems once they are loaded, or why they couldn't be. */
export type ModProblemState = { items?: ModProblem[]; error?: Error };

const inConflicts = (group: string): Route => ({ view: "mods", show: "conflicts", group });

/** The groups that are problems: conflicts, and patches that have no effect. */
const isProblem = (g: ConflictGroup) => !g.patch || !g.patch.applies;

/** The problems of the mod whose page `route` is, or of all mods for a Mods tab; none for other routes. */
export function useModProblems(route: Route | undefined): ModProblemState | undefined {
  const all = useMods();
  const path = route?.view === "package" ? route.path : undefined;
  const mods = route?.view === "mods" || (!!path && !!all.data?.packages.some((p) => p.path === path));
  const groups = useConflictGroups(mods);
  if (!mods) return undefined;
  const byPath = new Map(all.data?.packages.map((p) => [p.path, p]) ?? []);
  const nameOf = (p: string) => modName(byPath.get(p)?.rel ?? p);
  if (groups.error) return { error: groups.error };
  const shown = groups.data?.groups.filter((g) => isProblem(g) && (!path || g.packages.includes(path)));
  const labels = shown?.map((g) => (g.patch ? patchText(g.patch, nameOf) : groupLabel(g, nameOf)));
  return {
    items: shown?.map((g, i) => ({
      key: groupId(g),
      label: labels?.[i] ?? "",
      // Groups of the same name are told apart by their mods.
      detail: g.patch
        ? ""
        : [
            ...(labels?.filter((l) => l === labels[i]).length === 1 ? [] : [modsLabel(g, nameOf)]),
            resourcesText(g),
            ...categoryCounts(g.items).map(([c, n]) => `${categoryName(c)} ${n}`),
          ].join(", "),
      open: inConflicts(groupId(g)),
    })),
  };
}

/** What the status bar says of the mods: the conflicts, and patches that have no effect. */
export function useConflictSummary() {
  const groups = useConflictGroups();
  if (!groups.data) return undefined;
  const t = tally(groups.data.groups);
  return {
    text: t.inert ? `${conflictsText(t)}, ${count(t.inert, "patch has", "patches have")} no effect` : conflictsText(t),
    problems: t.conflicts + t.inert,
  };
}

export function ModProblems({ state }: { state: ModProblemState | undefined }) {
  const items = state?.items;
  if (state?.error)
    return (
      <Note kind="error" className={styles.empty}>
        {state.error.message}
      </Note>
    );
  if (!items)
    return (
      <Note kind="loading" className={styles.empty}>
        Loading
      </Note>
    );
  if (!items.length) return <Note className={styles.empty}>No conflicts</Note>;
  return (
    <ul className={styles.list} aria-label="Problems">
      {items.map((p) => (
        <li key={p.key} data-severity="warning">
          <Icon name="alert" size={13} />
          <button type="button" className={styles.row} onClick={() => navigate(p.open)}>
            {p.label}
            {p.detail && <span className={styles.nodes}>{p.detail}</span>}
          </button>
        </li>
      ))}
    </ul>
  );
}
