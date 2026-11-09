// The Sources sidebar's game data in the user folder: collections, pet breeds and coats, which the game copies from
// its templates and writes itself. A folder lists the packages that aren't as the game ships them.
import { useMemo } from "react";
import type { Package } from "../api/Package";
import { useEditors } from "../lib/editors";
import { num } from "../lib/format";
import { usePackages } from "../lib/queries";
import { navigate } from "../route";
import { Icon } from "../ui/Icon";
import { QueryState } from "../ui/Note";
import { Tree, type TreeNode } from "../ui/Tree";
import styles from "../ui/Tree.module.css";
import { GAME_DATA, gameDataText, isGameData } from "../views/mods/gameMods";

const topFolder = (p: Package) => p.rel.split("/")[0].toLowerCase();

export function GameDataTree() {
  const packages = usePackages();
  const route = useEditors((s) => s.focused?.route);
  const selected = route?.view === "package" ? route.path : undefined;
  const nodes = useMemo(() => {
    const data = (packages.data?.items ?? []).filter(isGameData);
    return GAME_DATA.flatMap(([folder, name]): TreeNode[] => {
      const inFolder = data.filter((p) => topFolder(p) === folder.toLowerCase());
      if (!inFolder.length) return [];
      const shipped = inFolder.filter((p) => p.provenance === "maxis").length;
      const changed = inFolder.filter((p) => p.provenance !== "maxis");
      return [
        {
          id: folder,
          label: name,
          count: num(inFolder.length),
          children: [
            ...changed.map((p) => ({
              id: p.path,
              label: p.rel.split("/").pop() ?? p.rel,
              title: p.path,
              icon: <Icon name="file" size={14} />,
              count: gameDataText(p),
              current: p.path === selected,
              onActivate: () => navigate({ view: "package", path: p.path }),
            })),
            ...(shipped
              ? [{ id: `${folder}:shipped`, label: `${num(shipped)} as the game ships them`, muted: true }]
              : []),
          ],
        },
      ];
    });
  }, [packages.data, selected]);
  if (packages.isPending || packages.error) return <QueryState query={packages} className={styles.note} />;
  return <Tree label="Game data" nodes={nodes} />;
}
