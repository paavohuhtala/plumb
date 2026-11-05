// The Browser sidebar view: every package of the install and the user folder, by pack and folder.
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "../client";
import { useEditors } from "../lib/editors";
import { navigate } from "../route";
import { Icon } from "../ui/Icon";
import { SearchField } from "../ui/SearchField";
import type { Page } from "../api/Page";
import type { Package } from "../api/Package";
import styles from "./PackageBrowser.module.css";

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

function FolderRows({
  folder,
  depth,
  open,
  selected,
}: {
  folder: Folder;
  depth: number;
  open: boolean;
  selected?: string;
}) {
  const [expanded, setExpanded] = useState(open);
  const indent = { paddingLeft: 6 + depth * 12 };
  return (
    <li>
      <button
        type="button"
        className={styles.row}
        style={indent}
        aria-expanded={expanded}
        onClick={() => setExpanded(!expanded)}
      >
        <span className={styles.twisty}>{expanded ? "▾" : "▸"}</span>
        <span className={styles.name}>{folder.name}</span>
        <span className={styles.count}>{count(folder)}</span>
      </button>
      {expanded && (
        <ul className={styles.list}>
          {[...folder.folders.values()].map((f) => (
            <FolderRows key={f.name} folder={f} depth={depth + 1} open={false} selected={selected} />
          ))}
          {folder.packages.map((p) => (
            <li key={p.path}>
              <button
                type="button"
                className={styles.row}
                style={{ paddingLeft: 6 + (depth + 1) * 12 + 16 }}
                aria-current={p.path === selected || undefined}
                title={p.error ?? p.path}
                onClick={() => navigate({ view: "package", path: p.path })}
              >
                <Icon name="file" size={14} />
                <span className={styles.name}>{p.rel.split("/").pop()}</span>
                {p.role !== "live" && <span className={styles.count}>{p.role}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

export function PackageBrowser() {
  const [filter, setFilter] = useState("");
  const route = useEditors((s) => s.focused?.route);
  const selected = route?.view === "package" ? route.path : undefined;
  const packages = useQuery({
    queryKey: ["packages"],
    queryFn: () => get<Page<Package>>("packages", { limit: 10000 }),
  });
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
      {packages.isPending && <p className={styles.note}>Loading</p>}
      {packages.error && <p className={styles.error}>{packages.error.message}</p>}
      <ul className={styles.tree}>
        {groups.map(({ pack, root }) => (
          <FolderRows
            key={pack + filter}
            folder={{ ...root, name: pack }}
            depth={0}
            open={filter !== ""}
            selected={selected}
          />
        ))}
      </ul>
    </>
  );
}
