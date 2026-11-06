// The Browser's Lua API: the global functions, then the namespace tables and classes. A name opens the API at it.
import { useState } from "react";
import type { LuaOwner } from "../api/LuaOwner";
import { useEditors } from "../lib/editors";
import { useLua } from "../lib/queries";
import { navigate } from "../route";
import { ownerAnchor, ownerTitle } from "../views/lua/lua";
import styles from "../ui/Tree.module.css";

function Row({ owner, depth, current }: { owner: LuaOwner; depth: number; current: string | undefined }) {
  return (
    <li>
      <div className={styles.split} style={{ paddingLeft: depth * 12 }}>
        <span className={styles.expander} />
        <button
          type="button"
          className={styles.row}
          aria-current={current === ownerAnchor(owner) || undefined}
          onClick={() => navigate({ view: "lua", at: ownerAnchor(owner) })}
        >
          <span className={styles.name}>{ownerTitle(owner)}</span>
          <span className={styles.count}>{owner.functions.length}</span>
        </button>
      </div>
    </li>
  );
}

function Group({ title, owners, current }: { title: string; owners: LuaOwner[]; current: string | undefined }) {
  const [open, setOpen] = useState(owners.some((o) => ownerAnchor(o) === current));
  return (
    <li>
      <div className={styles.split}>
        <button
          type="button"
          className={styles.expander}
          aria-expanded={open}
          aria-label={`${open ? "Collapse" : "Expand"} ${title}`}
          onClick={() => setOpen(!open)}
        >
          {open ? "▾" : "▸"}
        </button>
        <button type="button" className={styles.row} onClick={() => setOpen(!open)}>
          <span className={styles.name}>{title}</span>
          <span className={styles.count}>{owners.length}</span>
        </button>
      </div>
      {open && (
        <ul className={styles.list}>
          {owners.map((o) => (
            <Row key={o.name} owner={o} depth={1} current={current} />
          ))}
        </ul>
      )}
    </li>
  );
}

export function LuaTree() {
  const lua = useLua();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "lua" ? route.at : undefined;
  if (lua.isPending) return <p className={styles.note}>Loading</p>;
  if (lua.error) return <p className={styles.error}>{lua.error.message}</p>;
  const of = (kind: string) =>
    lua.data.owners.filter((o) => o.kind === kind).toSorted((a, b) => a.name.localeCompare(b.name));
  return (
    <div className={styles.tree}>
      <ul className={styles.list}>
        {of("global").map((o) => (
          <Row key="globals" owner={o} depth={0} current={current} />
        ))}
        <Group title="Namespaces" owners={of("namespace")} current={current} />
        <Group title="Classes" owners={of("class")} current={current} />
      </ul>
    </div>
  );
}
