// The Browser sidebar view: every package of the install and the user folder, by pack and folder.
import { useMemo, useState } from "react";
import { useEditors } from "../lib/editors";
import { usePackages } from "../lib/queries";
import { navigate } from "../route";
import { Icon } from "../ui/Icon";
import { Tree, type TreeNode } from "../ui/Tree";
import { SearchField } from "../ui/SearchField";
import type { Package } from "../api/Package";
import styles from "../ui/Tree.module.css";
import { Note, QueryState } from "../ui/Note";
import { listCount } from "../lib/format";

type Folder = { name: string; folders: Map<string, Folder>; packages: Package[] };

function tree(packages: Package[]): Folder {
  const root: Folder = { name: "", folders: new Map(), packages: [] };
  for (const p of packages) {
    const parts = p.rel.split("/");
    let at = root;
    for (const part of parts.slice(0, -1)) {
      let next = at.folders.get(part);
      if (!next) at.folders.set(part, (next = { name: part, folders: new Map(), packages: [] }));
      at = next;
    }
    at.packages.push(p);
  }
  return root;
}

function count(f: Folder): number {
  let n = f.packages.length;
  for (const sub of f.folders.values()) n += count(sub);
  return n;
}

/** A folder and what is beneath it as tree rows; `id` is its path, which stays the same as a filter narrows the list. */
function folderNode(folder: Folder, id: string, selected: string | undefined): TreeNode {
  return {
    id,
    label: folder.name,
    count: count(folder),
    children: [
      ...[...folder.folders.values()].map((f) => folderNode(f, `${id}/${f.name}`, selected)),
      ...folder.packages.map((p) => ({
        id: p.path,
        label: p.rel.split("/").pop() ?? p.rel,
        title: p.error ?? p.path,
        icon: <Icon name="file" size={14} />,
        count: p.role !== "live" ? p.role : undefined,
        current: p.path === selected,
        onActivate: () => navigate({ view: "package", path: p.path }),
      })),
    ],
  };
}

export function PackageBrowser() {
  const [filter, setFilter] = useState("");
  const route = useEditors((s) => s.focused?.route);
  const selected = route?.view === "package" ? route.path : undefined;
  const packages = usePackages();
  const groups = useMemo(() => {
    const needle = filter.toLowerCase();
    const items = (packages.data?.items ?? []).filter((p) => p.rel.toLowerCase().includes(needle));
    const byPack = new Map<string, Package[]>();
    for (const p of items) {
      const list = byPack.get(p.pack);
      if (list) list.push(p);
      else byPack.set(p.pack, [p]);
    }
    return [...byPack].map(([pack, ps]) => ({ pack: ps[0].layer === "user" ? "User content" : pack, root: tree(ps) }));
  }, [packages.data, filter]);
  return (
    <>
      <SearchField label="Filter packages" value={filter} onChange={setFilter} />
      <QueryState query={packages} className={styles.note} />
      {packages.data && packages.data.total > packages.data.items.length && (
        <Note className={styles.note}>
          {listCount(packages.data.items.length, packages.data.items.length, packages.data.total, "package")}
        </Note>
      )}
      <Tree
        label="Packages"
        // A filter shows every folder with a match open.
        openAll={filter !== ""}
        nodes={groups.map(({ pack, root }) => folderNode({ ...root, name: pack }, `pack:${pack}`, selected))}
      />
    </>
  );
}
