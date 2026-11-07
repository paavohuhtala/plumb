// The sidebar's tree: one accessible tree for the catalog, packages, mods, documentation and Lua API. Arrow keys move
// between rows, Right and Left open and close a branch or step in and out of it, Enter activates a row, and Home and
// End go to the ends. One row is in the tab order; the others are reached by the arrows.
import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import styles from "./Tree.module.css";

export type TreeNode = {
  /** Unique within the tree. */
  id: string;
  label: string;
  /** Hover text. */
  title?: string;
  icon?: ReactNode;
  count?: ReactNode;
  /** Drawn dimmer, such as a category with nothing in it. */
  muted?: boolean;
  /** The row for what the focused tab shows. */
  current?: boolean;
  /** A branch if it has any; the rows beneath it. */
  children?: TreeNode[];
  /** A branch starts open. */
  open?: boolean;
  /** What a click or Enter on the row does; without it, a branch opens and closes. */
  onActivate?: () => void;
};

type Row = { node: TreeNode; level: number; parent: string | null; index: number; size: number };

const isBranch = (n: TreeNode) => !!n.children?.length;

export function Tree({
  label,
  nodes,
  openAll = false,
}: {
  label: string;
  nodes: TreeNode[];
  /** Every branch shows open, such as while a filter is finding rows. Opening and closing waits until it ends. */
  openAll?: boolean;
}) {
  const [toggled, setToggled] = useState(new Map<string, boolean>());
  const [focus, setFocus] = useState<string | null>(null);
  const items = useRef(new Map<string, HTMLLIElement>());
  const isOpen = (n: TreeNode) => openAll || (toggled.get(n.id) ?? n.open ?? false);
  const toggle = (n: TreeNode, open = !isOpen(n)) => setToggled((m) => new Map(m).set(n.id, open));

  const rows: Row[] = [];
  const walk = (list: TreeNode[], level: number, parent: string | null) => {
    list.forEach((node, index) => {
      rows.push({ node, level, parent, index, size: list.length });
      if (isBranch(node) && isOpen(node)) walk(node.children!, level + 1, node.id);
    });
  };
  walk(nodes, 1, null);

  // The row in the tab order: the one last focused, else the one for what is shown, else the first.
  const stop = rows.find((r) => r.node.id === focus) ?? rows.find((r) => r.node.current) ?? rows[0];

  const go = (row: Row | undefined) => {
    if (!row) return;
    setFocus(row.node.id);
    items.current.get(row.node.id)?.focus();
  };
  const activate = (n: TreeNode) => (n.onActivate ? n.onActivate() : isBranch(n) && toggle(n));

  const onKeyDown = (e: KeyboardEvent, at: number) => {
    const { node, parent } = rows[at];
    switch (e.key) {
      case "ArrowDown":
        go(rows[at + 1]);
        break;
      case "ArrowUp":
        go(rows[at - 1]);
        break;
      case "Home":
        go(rows[0]);
        break;
      case "End":
        go(rows.at(-1));
        break;
      case "ArrowRight":
        if (!isBranch(node)) return;
        if (!isOpen(node)) toggle(node, true);
        else go(rows[at + 1]);
        break;
      case "ArrowLeft":
        if (isBranch(node) && isOpen(node) && !openAll) toggle(node, false);
        else go(rows.find((r) => r.node.id === parent));
        break;
      case "Enter":
      case " ":
        activate(node);
        break;
      default:
        return;
    }
    e.preventDefault();
  };

  return (
    <ul role="tree" aria-label={label} className={styles.tree}>
      {rows.map(({ node, level, index, size }, at) => (
        // The row is the tree item, with the arrow keys on it; the rule can't see the role the tree pattern gives it.
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
        <li
          key={node.id}
          ref={(el) => {
            if (el) items.current.set(node.id, el);
            else items.current.delete(node.id);
          }}
          role="treeitem"
          aria-level={level}
          aria-setsize={size}
          aria-posinset={index + 1}
          aria-expanded={isBranch(node) ? isOpen(node) : undefined}
          aria-current={node.current || undefined}
          tabIndex={node === stop?.node ? 0 : -1}
          className={styles.item}
          data-muted={node.muted || undefined}
          style={{ paddingLeft: 6 + (level - 1) * 12 }}
          title={node.title}
          onKeyDown={(e) => onKeyDown(e, at)}
          onClick={() => {
            setFocus(node.id);
            activate(node);
          }}
        >
          {isBranch(node) ? (
            // A click on the chevron opens or closes the branch without activating the row.
            // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions
            <span
              className={styles.chevron}
              aria-hidden="true"
              onClick={(e) => {
                e.stopPropagation();
                setFocus(node.id);
                toggle(node);
              }}
            >
              {isOpen(node) ? "▾" : "▸"}
            </span>
          ) : (
            <span className={styles.chevron} aria-hidden="true" />
          )}
          {node.icon}
          <span className={styles.name}>{node.label}</span>
          {node.count !== undefined && <span className={styles.count}>{node.count}</span>}
        </li>
      ))}
    </ul>
  );
}
