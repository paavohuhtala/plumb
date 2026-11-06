// The Browser's catalog: categories the way Buy and Build mode group them. A category's name opens the list of
// everything under it; only the chevron expands it.
import { useState } from "react";
import type { Category } from "../api/Category";
import { useEditors } from "../lib/editors";
import { useCatalog } from "../lib/queries";
import { navigate } from "../route";
import styles from "../ui/Tree.module.css";
import { num } from "../lib/format";

/** Buy mode starts expanded, and so does every category above the one shown. */
function openByDefault(path: string, current: string | undefined) {
  return path === "buy" || (current !== undefined && current.startsWith(`${path}/`));
}

function Rows({
  categories,
  depth,
  current,
  expanded,
  toggle,
}: {
  categories: Category[];
  depth: number;
  current: string | undefined;
  expanded: Map<string, boolean>;
  toggle: (path: string, open: boolean) => void;
}) {
  return (
    <ul className={styles.list}>
      {categories.map((c) => {
        const open = expanded.get(c.path) ?? openByDefault(c.path, current);
        return (
          <li key={c.path}>
            <div className={styles.split} style={{ paddingLeft: depth * 12 }}>
              {c.children.length > 0 ? (
                <button
                  type="button"
                  className={styles.expander}
                  aria-expanded={open}
                  aria-label={`${open ? "Collapse" : "Expand"} ${c.name}`}
                  onClick={() => toggle(c.path, !open)}
                >
                  {open ? "▾" : "▸"}
                </button>
              ) : (
                <span className={styles.expander} />
              )}
              <button
                type="button"
                className={[styles.row, c.count === 0 ? styles.empty : ""].join(" ")}
                aria-current={c.path === current || undefined}
                onClick={() => navigate({ view: "catalog", path: c.path })}
              >
                <span className={styles.name}>{c.name}</span>
                <span className={styles.count}>{num(c.count)}</span>
              </button>
            </div>
            {open && c.children.length > 0 && (
              <Rows categories={c.children} depth={depth + 1} current={current} expanded={expanded} toggle={toggle} />
            )}
          </li>
        );
      })}
    </ul>
  );
}

export function CatalogTree() {
  const catalog = useCatalog();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "catalog" ? route.path : undefined;
  const [expanded, setExpanded] = useState(new Map<string, boolean>());
  const toggle = (path: string, open: boolean) => setExpanded((m) => new Map(m).set(path, open));
  if (catalog.isPending) return <p className={styles.note}>Loading</p>;
  if (catalog.error) return <p className={styles.error}>{catalog.error.message}</p>;
  return (
    <div className={styles.tree}>
      <Rows categories={catalog.data} depth={0} current={current} expanded={expanded} toggle={toggle} />
    </div>
  );
}
