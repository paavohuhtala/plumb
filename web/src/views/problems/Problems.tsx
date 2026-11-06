// The Problems panel: what the decompiler says about the focused tree (jumps it couldn't structure, copied nodes,
// calls that differ between users, why it failed), or the conflicts of the focused Mods tab. A row with nodes
// selects them in the tree's code.
import type { Severity } from "../../api/Severity";
import { useState } from "react";
import type { Source } from "../../api/Source";
import { errorMessage } from "../../client";
import type { SourceDiagnostic } from "../../api/SourceDiagnostic";
import { useEditors } from "../../lib/editors";
import { useOpenFile, useSource } from "../../lib/queries";
import { selectNodes, useFocusedTree } from "../../lib/selection";
import { navigate } from "../../route";
import { Icon, type IconName } from "../../ui/Icon";
import { ModProblems, useModProblems } from "./ModProblems";
import styles from "./Problems.module.css";
import { count } from "../../lib/format";
import { Note } from "../../ui/Note";

/** The diagnostics as the status bar counts them: errors and warnings are problems, the rest hints. */
export function countText(diagnostics: SourceDiagnostic[]): string {
  const problems = diagnostics.filter((d) => d.severity !== "info").length;
  const hints = diagnostics.length - problems;
  if (!diagnostics.length) return "No problems";
  return [problems && count(problems, "problem"), hints && count(hints, "hint")].filter(Boolean).join(", ");
}

/** The focused tree's Sima, or none while no tree is focused. */
function useFocusedSima(): Source | undefined {
  const tree = useFocusedTree();
  const source = useSource(tree?.key ?? "", "sima", tree?.owner ?? null, !!tree);
  return tree ? source.data : undefined;
}

/** The focused tree's Sima diagnostics, or none while no tree is focused. */
export const useFocusedProblems = (): SourceDiagnostic[] | undefined => useFocusedSima()?.diagnostics;

/** The annotation file's path, with buttons that open it in the user's editor or copy it. */
function FilePath({ path }: { path: string }) {
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const openFile = useOpenFile();
  const open = async () => {
    try {
      await openFile.mutateAsync({ path, line: null });
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(path);
      setCopied(true);
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
  };
  return (
    <>
      <span className={styles.path} title={path}>
        {path}
      </span>
      <button type="button" className={styles.copy} onClick={() => void open()}>
        Open
      </button>
      <button type="button" className={styles.copy} data-quiet onClick={() => void copy()}>
        {copied ? "Copied" : "Copy path"}
      </button>
      {error && (
        <span className={styles.error} role="alert">
          {error}
        </span>
      )}
    </>
  );
}

const ICON: Record<Severity, IconName> = { error: "err", warning: "alert", info: "info" };

export function Problems() {
  const tree = useFocusedTree();
  const route = useEditors((s) => s.focused?.route);
  const sima = useFocusedSima();
  const modItems = useModProblems(route);
  const diagnostics = sima?.diagnostics;
  if (route?.view === "mods") return <ModProblems state={modItems} />;
  if (!tree || !diagnostics)
    return <Note className={styles.empty}>Problems show for the tree or the mods in the focused editor.</Note>;
  if (!diagnostics.length) return <Note className={styles.empty}>No problems</Note>;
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
          <Icon name={ICON[d.severity]} size={13} />
          {d.nodes.length > 0 ? (
            <button type="button" className={styles.row} onClick={() => select(d.nodes)}>
              {d.message}
              <span className={styles.nodes}>{d.nodes.map((n) => `n${n}`).join(", ")}</span>
            </button>
          ) : (
            <span>{d.message}</span>
          )}
          {d.code === "stale_annotations" && sima?.annotations && <FilePath path={sima.annotations.path} />}
        </li>
      ))}
    </ul>
  );
}
