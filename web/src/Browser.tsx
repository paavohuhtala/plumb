// The left sidebar: every package of the install and the user folder, by pack and folder.
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "./client";
import { navigate } from "./route";
import type { Page } from "./api/Page";
import type { Package } from "./api/Package";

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

function FolderView({ folder, open, selected }: { folder: Folder; open: boolean; selected?: string }) {
  const [expanded, setExpanded] = useState(open);
  return (
    <li>
      {folder.name && (
        <button className="row" onClick={() => setExpanded(!expanded)}>
          {expanded ? "▾" : "▸"} {folder.name} <span className="muted">{count(folder)}</span>
        </button>
      )}
      {(expanded || !folder.name) && (
        <ul>
          {[...folder.folders.values()].map((f) => (
            <FolderView key={f.name} folder={f} open={false} selected={selected} />
          ))}
          {folder.packages.map((p) => (
            <li key={p.path}>
              <button
                className={p.path === selected ? "row on" : "row"}
                title={p.error ?? p.path}
                onClick={() => navigate({ view: "package", path: p.path })}
              >
                {p.rel.split("/").pop()} {p.role !== "live" && <span className="muted">{p.role}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

export function Browser({ selected }: { selected?: string }) {
  const [filter, setFilter] = useState("");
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
    <nav className="browser">
      <input placeholder="Filter packages" value={filter} onChange={(e) => setFilter(e.target.value)} />
      {packages.isPending && <p className="muted">Loading</p>}
      {packages.error && <p className="error">{packages.error.message}</p>}
      <ul>
        {groups.map(({ pack, root }) => (
          <FolderView key={pack + filter} folder={{ ...root, name: pack }} open={filter !== ""} selected={selected} />
        ))}
      </ul>
    </nav>
  );
}
