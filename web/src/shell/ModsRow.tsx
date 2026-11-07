// The Browser's Mods: the installed mods, opened as one list in load order, and the mods whose shared keys differ
// most from other mods' copies, the likeliest to conflict.
import { useEditors } from "../lib/editors";
import { useMods } from "../lib/queries";
import { navigate } from "../route";
import { differing, modName, sharedText } from "../views/mods/mods";
import styles from "../ui/Tree.module.css";
import { num } from "../lib/format";
import { QueryState } from "../ui/Note";
import { Tree } from "../ui/Tree";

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
    <Tree
      label="Mods"
      nodes={[
        {
          id: "all",
          label: "All mods",
          count: num(mods.data.packages.length),
          current: current === "",
          // The mods that differ sit under it, as the Browser has always shown them.
          open: true,
          children: shared.map((p) => ({
            id: p.path,
            label: modName(p.rel),
            title: sharedText(p),
            count: num(differing(p)),
            current: current === p.path,
            onActivate: () => navigate({ view: "mods", path: p.path }),
          })),
          onActivate: () => navigate({ view: "mods" }),
        },
      ]}
    />
  );
}
