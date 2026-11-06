// A tree's page, as in mockup 05: its code in Sima or assembly, its control flow, its calls and its copies. A shared tree reads
// differently for each object that runs it, so the page shows who it is read for and offers the others. The view
// and the owner are part of the route; the owner is part of the tab's key.
import { useEffect, useState, type KeyboardEvent, type ReactNode } from "react";
import type { Tree } from "../../api/Tree";
import { retarget } from "../../lib/editors";
import { useLayout } from "../../lib/layout";
import { selectNodes, selectTarget, usePendingNodes, useSelectedNodes, useSelectedTarget } from "../../lib/selection";
import { useSource, useTree, type Syntax } from "../../lib/queries";
import { treeRef, treeUri } from "../../lib/tree";
import { navigate, type TreePart } from "../../route";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { LocationBar, type Crumb } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { Overrides } from "../overrides/Overrides";
import { CodeView } from "./CodeView";
import { VersionDiff } from "../diff/VersionDiff";
import { GraphView } from "./graph/GraphView";
import { OwnerMenu } from "./OwnerMenu";
import { TreeCalls } from "./TreeCalls";
import styles from "./TreePage.module.css";
import { count } from "../../lib/format";
import { bareKey } from "../../lib/keys";
import { Note } from "../../ui/Note";

type View = TreePart | "sima";

const VIEWS = [
  ["sima", "Sima"],
  ["assembly", "Assembly"],
  ["graph", "Graph"],
  ["calls", "Calls"],
  ["overrides", "Overrides"],
] as const;

/** What the text is, by where it came from. */
const ORIGIN: Record<string, string> = { decompiled: "Decompiled", disassembled: "Disassembled", project: "Project" };

const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function crumbsOf(t: Tree): Crumb[] {
  const owner = t.objects[0];
  const scope: Crumb =
    t.scope === "private" && owner
      ? { name: owner.name ?? "Object", onClick: () => navigate({ view: "resource", key: owner.key, part: "code" }) }
      : { name: t.scope === "global" ? "Globals" : (t.library?.name ?? "Library") };
  return [scope, { name: t.name ?? bareKey(t.key) }];
}

/** The tree's code in `syntax`, under a strip saying where it came from and what it leaves out; `children` go in
 *  the strip. Decompiler diagnostics are listed in Problems, not in the text. */
function Code({
  tabId,
  treeKey,
  owner,
  syntax,
  children,
}: {
  tabId: string;
  treeKey: string;
  owner: string | null;
  syntax: Syntax;
  children?: ReactNode;
}) {
  const query = useSource(treeKey, syntax, owner);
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
        annotatable={source.origin !== "project"}
      />
    </>
  );
}

/** One view of the tree. Space switches between Assembly and Graph, the two forms of the same nodes. */
function Pane({
  tabId,
  treeKey,
  owner,
  tree,
  view,
  onView,
  label,
}: {
  tabId: string;
  treeKey: string;
  owner: string | null;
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
      {view === "sima" && <Code tabId={tabId} treeKey={treeKey} owner={owner} syntax="sima" />}
      {view === "assembly" && (
        <Code tabId={tabId} treeKey={treeKey} owner={owner} syntax={exact ? "sasm_exact" : "sasm"}>
          <button type="button" className={styles.toggle} aria-pressed={exact} onClick={() => setExact(!exact)}>
            Every byte
          </button>
        </Code>
      )}
      {view === "graph" && (
        <GraphView
          treeKey={treeKey}
          owner={owner}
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

export function TreePage({ tabId, uri, part }: { tabId: string; uri: string; part?: TreePart }) {
  const { key, owner } = treeRef(uri);
  const tree = useTree(uri);
  const t = tree.data;
  const view: View = part ?? "sima";
  // The second view of a split, beside the first; the first is the route's.
  const [second, setSecond] = useState<View | null>(null);
  // Shown for a reference to a node, such as a call site: select it.
  const [pending, taken] = usePendingNodes(key);
  useEffect(() => {
    if (!pending) return;
    selectNodes(tabId, key, pending);
    taken();
  }, [pending, tabId, key, taken]);
  const show = (v: View) =>
    navigate(v === "sima" ? { view: "resource", key: uri } : { view: "resource", key: uri, part: v });
  const readFor = (o: string | null) =>
    retarget(tabId, { view: "resource", key: treeUri({ key, owner: o }), ...(part ? { part } : {}) });
  const pane = { tabId, treeKey: key, owner, tree: t };
  return (
    <div className={styles.view}>
      <LocationBar crumbs={t ? crumbsOf(t) : []}>
        {t && t.scope !== "private" && <OwnerMenu tree={t} owner={owner} onChange={readFor} />}
        <Segmented label="View" options={VIEWS} value={view} onChange={show} />
        <IconButton
          icon="split"
          label="Split editor"
          aria-pressed={second !== null}
          onClick={() => setSecond(second ? null : view === "sima" ? "assembly" : "sima")}
        />
      </LocationBar>
      {tree.error && (
        <Note kind="error" className={styles.note}>
          {tree.error.message}
        </Note>
      )}
      <div className={styles.panes}>
        <Pane {...pane} view={view} onView={show} label="First view" />
        {second && (
          <div className={styles.second}>
            <div className={styles.paneHead}>
              <Segmented label="Second view" options={VIEWS} value={second} onChange={setSecond} />
              <span className={styles.grow} />
              <IconButton icon="x" label="Close this view" onClick={() => setSecond(null)} />
            </div>
            <Pane {...pane} view={second} onView={setSecond} label="Second view" />
          </div>
        )}
      </div>
    </div>
  );
}
