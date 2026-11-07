// The Browser's catalog: categories the way Buy and Build mode group them. A category's name opens the list of
// everything under it; only the chevron (or the arrow keys) expands it.
import { useMemo } from "react";
import type { Category } from "../api/Category";
import { useEditors } from "../lib/editors";
import { useCatalog } from "../lib/queries";
import { navigate } from "../route";
import styles from "../ui/Tree.module.css";
import { num } from "../lib/format";
import { QueryState } from "../ui/Note";
import { Tree, type TreeNode } from "../ui/Tree";

/** Buy mode starts expanded, and so does every category above the one shown. */
function openByDefault(path: string, current: string | undefined) {
  return path === "buy" || (current !== undefined && current.startsWith(`${path}/`));
}

function nodes(categories: Category[], current: string | undefined): TreeNode[] {
  return categories.map((c) => ({
    id: c.path,
    label: c.name,
    count: num(c.count),
    muted: c.count === 0,
    current: c.path === current,
    open: openByDefault(c.path, current),
    children: nodes(c.children, current),
    onActivate: () => navigate({ view: "catalog", path: c.path }),
  }));
}

export function CatalogTree() {
  const catalog = useCatalog();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "catalog" ? route.path : undefined;
  const items = useMemo(() => (catalog.data ? nodes(catalog.data, current) : []), [catalog.data, current]);
  if (catalog.isPending || catalog.error) return <QueryState query={catalog} className={styles.note} />;
  return <Tree label="Catalog" nodes={items} />;
}
