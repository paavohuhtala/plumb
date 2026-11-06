// An object's interactions as a grid: a click shows one in the inspector, Enter or a double click opens its action.
import type { Object as GameObject } from "../../api/Object";
import { useEditors, usePicked } from "../../lib/editors";
import { treeFor } from "../../lib/tree";
import { navigate, type Route } from "../../route";
import { advertShort, whoText } from "./interactions";
import { TreeLinkView } from "../../ui/KeyLink";
import styles from "./ObjectPage.module.css";
import { useGridSelection } from "../../lib/grid";
import { Note } from "../../ui/Note";

export function Interactions({ o, tabId, route }: { o: GameObject; tabId: string; route: Route }) {
  const pick = useEditors((s) => s.pick);
  const selected = usePicked(tabId, route, "interaction")?.interaction.index;
  const rows = o.interactions;
  const grid = useGridSelection({
    id: `${tabId}-interactions`,
    rows,
    at: rows.findIndex((it) => it.index === selected),
    select: (i) => {
      pick(tabId, route, { kind: "interaction", object: o, interaction: rows[i] });
      document.getElementById(grid.row(i).id)?.scrollIntoView({ block: "nearest" });
    },
    open: (it) => it.action.tree && navigate({ view: "resource", key: treeFor(it.action.tree.key, o.group) }),
  });

  if (!rows.length) return <Note className={styles.note}>No interactions.</Note>;
  return (
    <table className={styles.table} aria-label="Interactions" {...grid.grid}>
      <thead>
        <tr>
          <th>Menu</th>
          <th>Who</th>
          <th>Advertises</th>
          <th className={styles.num}>Autonomy</th>
          <th>Action</th>
          <th>Guard</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((it, i) => (
          <tr key={it.index} {...grid.row(i)} className={styles.row}>
            <td title={it.menu_en ?? undefined}>{it.menu ?? <span className={styles.dim}>No menu text</span>}</td>
            <td>{whoText(it.who, it.flags) || <span className={styles.dim}>No one</span>}</td>
            <td>
              {it.adverts.length ? it.adverts.map(advertShort).join(", ") : <span className={styles.dim}>None</span>}
            </td>
            <td className={styles.num}>{it.autonomy}</td>
            <td>
              <TreeLinkView link={it.action} owner={o.group} />
            </td>
            <td>
              <TreeLinkView link={it.guard} owner={o.group} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
