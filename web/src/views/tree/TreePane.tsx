// One pane of a tree page: its code in a syntax, the assembly, the graph, the calls or the overrides.
import type { SourceOrigin } from "../../api/SourceOrigin";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import type { Tree } from "../../api/Tree";
import { useLayout } from "../../lib/layout";
import { selectNodes, selectTarget, useSelectedNodes, useSelectedTarget } from "../../lib/selection";
import type { Syntax } from "../../api/Syntax";
import { useSource } from "../../lib/queries";
import { type TreePart } from "../../route";
import { Icon } from "../../ui/Icon";
import { Overrides } from "../overrides/Overrides";
import { CodeView } from "./CodeView";
import { VersionDiff } from "../diff/VersionDiff";
import { GraphView } from "./graph/GraphView";
import { TreeCalls } from "./TreeCalls";
import styles from "./TreePage.module.css";
import { count } from "../../lib/format";
import { Note } from "../../ui/Note";
import { showReferences } from "../../lib/references";

export type View = TreePart | "sima";

const ORIGIN: Record<SourceOrigin, string> = {
  decompiled: "Decompiled",
  disassembled: "Disassembled",
  project: "Project",
};

const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function Code({
  tabId,
  treeKey,
  owner,
  copy,
  syntax,
  children,
}: {
  tabId: string;
  treeKey: string;
  owner: string | null;
  /** The copy's content hash, when it isn't the one in use. */
  copy: string | null;
  syntax: Syntax;
  children?: ReactNode;
}) {
  const query = useSource(treeKey, syntax, owner, true, copy);
  const selected = useSelectedNodes(tabId, treeKey);
  const lit = useSelectedTarget(tabId, treeKey);
  const source = query.data;
  if (query.error)
    return (
      <Note kind="error" className={styles.note}>
        {query.error.message}
      </Note>
    );
  if (!source)
    return (
      <Note kind="loading" className={styles.note}>
        Loading
      </Note>
    );
  const failed = source.diagnostics.find((d) => d.code === "decompile_failed");
  const hints = source.diagnostics.length - (failed ? 1 : 0);
  return (
    <>
      <div className={styles.lens}>
        <span>{source.origin === "project" && source.path ? source.path : ORIGIN[source.origin]}</span>
        {source.partial && <span>{sentence(source.partial)}</span>}
        {hints > 0 && (
          <button
            type="button"
            className={styles.lensLink}
            onClick={() => useLayout.getState().setBottomTab("problems")}
          >
            {count(hints, "hint")}
          </button>
        )}
        {children}
      </div>
      {failed && (
        <p className={styles.notice} title={failed.message}>
          <Icon name="alert" size={14} />
          <span>The decompiler couldn't structure this tree, so it shows as assembly.</span>
        </p>
      )}
      <CodeView
        source={source}
        label={source.syntax === "sima" ? "Sima" : "Assembly"}
        selected={selected}
        onSelect={(nodes) => selectNodes(tabId, treeKey, nodes)}
        lit={lit}
        onLight={(target) => selectTarget(tabId, treeKey, target)}
        // Annotations are on the copy in use; another copy only shows them.
        annotatable={source.origin !== "project" && !copy}
      />
    </>
  );
}

/** How many trees, interactions and hooks run the tree, as a link to their list in References. */
function Callers({ tree }: { tree: Tree | undefined }) {
  const n = tree ? tree.callers.length + tree.runs.length + tree.more : 0;
  if (!tree || !n) return null;
  return (
    <button type="button" className={styles.lensLink} onClick={() => showReferences(tree.key)}>
      {count(n, "caller")}
    </button>
  );
}

/** One view of the tree. Space switches between Assembly and Graph, the two forms of the same nodes. */
export function Pane({
  tabId,
  treeKey,
  owner,
  copy,
  tree,
  view,
  onView,
  label,
}: {
  tabId: string;
  treeKey: string;
  owner: string | null;
  copy: string | null;
  tree: Tree | undefined;
  view: View;
  onView: (view: View) => void;
  label: string;
}) {
  const selected = useSelectedNodes(tabId, treeKey);
  const [exact, setExact] = useState(false);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== " " || (e.target as HTMLElement).closest("input, textarea")) return;
    if (view !== "assembly" && view !== "graph") return;
    e.preventDefault();
    onView(view === "graph" ? "assembly" : "graph");
  };
  return (
    // Space reaches the pane from the code or graph inside it, which take focus.
    // oxlint-disable-next-line jsx-a11y/no-static-element-interactions
    <div className={styles.scroller} data-pane={label} onKeyDown={onKeyDown}>
      {view === "sima" && (
        <Code tabId={tabId} treeKey={treeKey} owner={owner} copy={copy} syntax="sima">
          <Callers tree={tree} />
        </Code>
      )}
      {view === "assembly" && (
        <Code tabId={tabId} treeKey={treeKey} owner={owner} copy={copy} syntax={exact ? "sasm_exact" : "sasm"}>
          <Callers tree={tree} />
          <button type="button" className={styles.toggle} aria-pressed={exact} onClick={() => setExact(!exact)}>
            Every byte
          </button>
        </Code>
      )}
      {view === "graph" && (
        <GraphView
          treeKey={treeKey}
          owner={owner}
          copy={copy}
          selected={selected}
          onSelect={(nodes) => selectNodes(tabId, treeKey, nodes)}
        />
      )}
      {view === "calls" && tree && <TreeCalls tree={tree} owner={owner} />}
      {view === "overrides" && (
        <div className={styles.page}>
          <Overrides resourceKey={treeKey} fields={false} />
          <VersionDiff resourceKey={treeKey} owner={owner} />
        </div>
      )}
    </div>
  );
}
