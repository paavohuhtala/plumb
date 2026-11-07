// A tree's callers and callees to a depth: as a graph, callers to the left and callees to the right, or as lists
// with the interactions and hooks that run it.
import { useState } from "react";
import type { Tree } from "../../api/Tree";
import { useCalls } from "../../lib/queries";
import { Label } from "../../ui/Label";
import { Segmented } from "../../ui/Segmented";
import { KeyLink } from "../../ui/KeyLink";
import { CallGraphView } from "./graph/CallGraphView";
import styles from "./TreePage.module.css";
import { bareKey } from "../../lib/keys";
import { num } from "../../lib/format";
import { Note } from "../../ui/Note";

const SHOW = [
  ["graph", "Graph"],
  ["list", "List"],
] as const;

const DIRECTIONS = [
  ["callers", "Callers"],
  ["callees", "Callees"],
] as const;

const DEPTHS = [1, 2, 3, 4, 5].map((d) => [String(d), String(d)] as const);

function CallList({ tree, owner, depth }: { tree: Tree; owner: string | null; depth: number }) {
  const [direction, setDirection] = useState<"callers" | "callees">("callers");
  const calls = useCalls(direction, tree.key, owner, depth);
  const c = calls.data;
  return (
    <div className={styles.page}>
      <Segmented label="Direction" options={DIRECTIONS} value={direction} onChange={setDirection} />
      {calls.error && (
        <Note kind="error" className={styles.note}>
          {calls.error.message}
        </Note>
      )}
      {c && c.nodes.length === 0 && <p className={styles.dim}>None</p>}
      {c && c.nodes.length > 0 && (
        <ul className={styles.calls} aria-label={direction === "callers" ? "Callers" : "Callees"}>
          {c.nodes.map((n, i) => (
            // A flattened tree, where the same callee can repeat: its position is its identity.
            // oxlint-disable-next-line react/no-array-index-key
            <li key={i} style={{ paddingLeft: `${(n.depth - 1) * 18}px` }}>
              {n.key ? <KeyLink named={{ key: n.key, name: n.name }} /> : <span className={styles.dim}>{n.label}</span>}
              {n.via !== "call" && (
                <span className={styles.dim}>
                  {n.label && n.via.startsWith("hook")
                    ? `${n.label} ${n.via}`
                    : `${n.label ? `"${n.label}" ` : ""}${n.via}`}
                </span>
              )}
              {n.repeat && <span className={styles.dim}>above</span>}
              {n.more > 0 && <span className={styles.dim}>and {num(n.more)} more</span>}
            </li>
          ))}
        </ul>
      )}
      {c && c.more > 0 && <p className={styles.dim}>And {num(c.more)} more</p>}
      {c?.truncated && <p className={styles.dim}>Cut short at the node limit</p>}
      {(tree.runs.length > 0 || tree.more > 0) && (
        <section className={styles.sect} aria-label="Run by">
          <Label as="h3">Run by</Label>
          <ul className={styles.calls}>
            {tree.runs.map((r) => (
              <li key={r.key + r.via + r.site}>
                <KeyLink named={{ key: r.key, name: bareKey(r.key) }} />
                <span className={styles.dim}>
                  {r.via.startsWith("hook")
                    ? `${r.label ?? ""} ${r.via}`
                    : `interaction ${r.site} "${r.label ?? ""}" ${r.via}`}
                </span>
              </li>
            ))}
          </ul>
          {tree.more > 0 && <p className={styles.dim}>And {num(tree.more)} more callers and runs</p>}
        </section>
      )}
    </div>
  );
}

/** `owner` resolves callees that depend on the running object; callers don't depend on it. */
export function TreeCalls({ tree, owner }: { tree: Tree; owner: string | null }) {
  const [show, setShow] = useState<"graph" | "list">("graph");
  const [depth, setDepth] = useState("2");
  return (
    <div className={styles.callsView}>
      <div className={styles.controls}>
        <Segmented label="Show" options={SHOW} value={show} onChange={setShow} />
        <span className={styles.grow} />
        <span className={styles.dim}>Depth</span>
        <Segmented label="Depth" options={DEPTHS} value={depth} onChange={setDepth} />
      </div>
      <div className={styles.callsBody}>
        {show === "graph" ? (
          <CallGraphView tree={tree} owner={owner} depth={Number(depth)} />
        ) : (
          <CallList tree={tree} owner={owner} depth={Number(depth)} />
        )}
      </div>
    </div>
  );
}
