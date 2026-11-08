// The Sources sidebar's mods: all of them, the conflicts between them, the game folder's, then the Downloads folders
// as the user sorted them, each opening the mod list filtered to it. Folders are never expanded into packages.
import { useMemo } from "react";
import { useEditors } from "../lib/editors";
import { num } from "../lib/format";
import { useGameMods, useMods } from "../lib/queries";
import { navigate, type Route } from "../route";
import { QueryState } from "../ui/Note";
import { Tree, type TreeNode } from "../ui/Tree";
import styles from "../ui/Tree.module.css";
import { folderTree, LOOSE, type FolderNode } from "../views/mods/mods";

type ModsRoute = Extract<Route, { view: "mods" }>;

function folders(list: FolderNode[], current: string | undefined): TreeNode[] {
  return list.map((f) => ({
    id: `folder:${f.path}`,
    label: f.name,
    title: f.path,
    count: num(f.count),
    current: f.path === current,
    open: current !== undefined && current.startsWith(`${f.path}/`),
    children: folders(f.children, current),
    onActivate: () => navigate({ view: "mods", folder: f.path }),
  }));
}

export function SourcesTree() {
  const mods = useMods();
  const game = useGameMods().data?.groups;
  const route = useEditors((s) => s.focused?.route);
  const at: ModsRoute | undefined = route?.view === "mods" ? route : undefined;
  const items = useMemo(() => {
    if (!mods.data) return [];
    const packages = mods.data.packages;
    const loose = packages.filter((p) => !p.rel.includes("/")).length;
    const plain = !at?.path && !at?.show && !at?.folder && !at?.only;
    const gameCount = game?.filter((g) => g.kind !== "neighbourhoods").reduce((n, g) => n + g.packages.length, 0);
    const nodes: TreeNode[] = [
      {
        id: "all",
        label: "All mods",
        count: num(packages.length),
        current: plain,
        onActivate: () => navigate({ view: "mods" }),
      },
      {
        id: "conflicts",
        label: "Conflicts",
        current: at?.show === "conflicts",
        onActivate: () => navigate({ view: "mods", show: "conflicts" }),
      },
    ];
    if (gameCount)
      nodes.push({
        id: "game",
        label: "In the game folder",
        count: num(gameCount),
        current: at?.only === "game",
        onActivate: () => navigate({ view: "mods", only: "game" }),
      });
    nodes.push(...folders(folderTree(packages), at?.folder));
    if (loose)
      nodes.push({
        id: "loose",
        label: "Not in a folder",
        count: num(loose),
        current: at?.folder === LOOSE,
        onActivate: () => navigate({ view: "mods", folder: LOOSE }),
      });
    return nodes;
  }, [mods.data, game, at?.path, at?.show, at?.folder, at?.only]);
  if (mods.isPending || mods.error)
    return <QueryState query={mods} loading="Reading every mod" className={styles.note} />;
  return <Tree label="Mods" nodes={items} />;
}
