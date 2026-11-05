// What the decompiler says about the focused tree: jumps it couldn't structure, copied nodes, calls that differ
// between users, and why it failed. A row with nodes selects them in the tree's code.
import type { SourceDiagnostic } from "../../api/SourceDiagnostic";
import { useEditors } from "../../lib/editors";
import { useSource } from "../../lib/queries";
import { selectNodes, useFocusedTree } from "../../lib/selection";
import { navigate } from "../../route";
import { Icon } from "../../ui/Icon";
import styles from "./Problems.module.css";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The diagnostics as the status bar counts them: errors and warnings are problems, the rest hints. */
export function countText(diagnostics: SourceDiagnostic[]): string {
  const problems = diagnostics.filter((d) => d.severity !== "info").length;
  const hints = diagnostics.length - problems;
  if (!diagnostics.length) return "No problems";
  return [problems && plural(problems, "problem"), hints && plural(hints, "hint")].filter(Boolean).join(", ");
}

/** The focused tree's Sima diagnostics, or none while no tree is focused. */
export function useFocusedProblems(): SourceDiagnostic[] | undefined {
  const tree = useFocusedTree();
  const source = useSource(tree?.key ?? "", "sima", tree?.owner ?? null, !!tree);
  return tree ? source.data?.diagnostics : undefined;
}

const ICON = { error: "err", warning: "alert", info: "info" } as const;

export function Problems() {
  const tree = useFocusedTree();
  const route = useEditors((s) => s.focused?.route);
  const diagnostics = useFocusedProblems();
  if (!tree || !diagnostics) return <p className={styles.empty}>Problems show for the tree in the focused editor.</p>;
  if (!diagnostics.length) return <p className={styles.empty}>No problems</p>;
  const select = (nodes: number[]) => {
    selectNodes(tree.tabId, tree.key, nodes);
    // Selection shows in the code views; from Calls or Overrides, go to the Sima.
    if (route?.view === "resource" && route.part !== "assembly") navigate({ view: "resource", key: route.key });
  };
  return (
    <ul className={styles.list} aria-label="Problems">
      {diagnostics.map((d, i) => (
        // Diagnostics come in the daemon's order, and the same code can repeat.
        // oxlint-disable-next-line react/no-array-index-key
        <li key={i} data-severity={d.severity}>
          <Icon name={ICON[d.severity as keyof typeof ICON] ?? "info"} size={13} />
          {d.nodes.length > 0 ? (
            <button type="button" className={styles.row} onClick={() => select(d.nodes)}>
              {d.message}
              <span className={styles.nodes}>{d.nodes.map((n) => `n${n}`).join(", ")}</span>
            </button>
          ) : (
            <span>{d.message}</span>
          )}
        </li>
      ))}
    </ul>
  );
}
