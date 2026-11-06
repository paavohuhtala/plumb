// A tree's page, as in mockup 05: its code in Sima or assembly, its control flow, its calls and its copies. A shared tree reads
// differently for each object that runs it, so the page shows who it is read for and offers the others. The view
// and the owner are part of the route; the owner is part of the tab's key.
import { useEffect, useState } from "react";
import type { Tree } from "../../api/Tree";
import { retarget } from "../../lib/editors";
import { selectNodes, usePendingNodes } from "../../lib/selection";
import { useTree } from "../../lib/queries";
import { treeRef, treeUri } from "../../lib/tree";
import { navigate, type TreePart } from "../../route";
import { IconButton } from "../../ui/IconButton";
import { LocationBar, type Crumb } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { OwnerMenu } from "./OwnerMenu";
import styles from "./TreePage.module.css";
import { bareKey } from "../../lib/keys";
import { Note } from "../../ui/Note";
import { Pane, type View } from "./TreePane";

const VIEWS = [
  ["sima", "Sima"],
  ["assembly", "Assembly"],
  ["graph", "Graph"],
  ["calls", "Calls"],
  ["overrides", "Overrides"],
] as const;

/** What the text is, by where it came from. */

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
