// A tree's callers or callees to a depth, and the interactions and hooks that run it.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "../../client";
import type { CallTree } from "../../api/CallTree";
import type { Tree } from "../../api/Tree";
import { useLang } from "../../lib/language";
import { Label } from "../../ui/Label";
import { Segmented } from "../../ui/Segmented";
import { KeyLink } from "../object/links";
import styles from "./TreePage.module.css";

const DIRECTIONS = [
  ["callers", "Callers"],
  ["callees", "Callees"],
] as const;

const DEPTHS = [1, 2, 3, 4, 5].map((d) => [String(d), String(d)] as const);

/** `owner` resolves callees that depend on the running object; callers don't depend on it. */
export function TreeCalls({ tree, owner }: { tree: Tree; owner: string | null }) {
  const [direction, setDirection] = useState<"callers" | "callees">("callers");
  const [depth, setDepth] = useState("2");
  const lang = useLang();
  const by = direction === "callees" ? owner : null;
  const calls = useQuery({
    queryKey: [direction, tree.key, by, Number(depth), lang],
    queryFn: () => get<CallTree>(direction, { key: tree.key, owner: by ?? undefined, depth, lang }),
    enabled: !!lang,
  });
  const c = calls.data;
  return (
    <div className={styles.page}>
      <div className={styles.controls}>
        <Segmented label="Direction" options={DIRECTIONS} value={direction} onChange={setDirection} />
        <span className={styles.dim}>Depth</span>
        <Segmented label="Depth" options={DEPTHS} value={depth} onChange={setDepth} />
      </div>
      {calls.error && <p className={styles.error}>{calls.error.message}</p>}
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
              {n.more > 0 && <span className={styles.dim}>and {n.more} more</span>}
            </li>
          ))}
        </ul>
      )}
      {c && c.more > 0 && <p className={styles.dim}>And {c.more} more</p>}
      {c?.truncated && <p className={styles.dim}>Cut short at the node limit</p>}
      {tree.runs.length > 0 && (
        <section className={styles.sect} aria-label="Run by">
          <Label as="h3">Run by</Label>
          <ul className={styles.calls}>
            {tree.runs.map((r) => (
              <li key={r.key + r.via + r.site}>
                <KeyLink named={{ key: r.key, name: r.key.replace(/^plumb:/, "") }} />
                <span className={styles.dim}>
                  {r.via.startsWith("hook")
                    ? `${r.label ?? ""} ${r.via}`
                    : `interaction ${r.site} "${r.label ?? ""}" ${r.via}`}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
