// The Sources sidebar's Maxis packs: the base game and each pack in release order, each opening its page.
import { useEditors } from "../lib/editors";
import { num } from "../lib/format";
import { usePacks } from "../lib/queries";
import { navigate } from "../route";
import { QueryState } from "../ui/Note";
import { Tree } from "../ui/Tree";
import styles from "../ui/Tree.module.css";

export function PacksTree() {
  const packs = usePacks();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "pack" ? route.code : undefined;
  if (packs.isPending || packs.error) return <QueryState query={packs} className={styles.note} />;
  return (
    <Tree
      label="Maxis"
      nodes={packs.data
        .filter((p) => p.layer === "game")
        .map((p) => ({
          id: p.code,
          label: p.name,
          title: p.code,
          count: num(p.live),
          current: p.code === current,
          onActivate: () => navigate({ view: "pack", code: p.code }),
        }))}
    />
  );
}
