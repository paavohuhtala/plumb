// The inspector beside a tree page: what the tree is, where it lives, who it is read for, and the selected node with
// its annotations.
import type { Scope } from "../../api/Scope";
import { useSelectedNodes, useSelectedTarget } from "../../lib/selection";
import { useGraph, useSource, useTree } from "../../lib/queries";
import { NodeDetail } from "./NodeDetail";
import { treeRef } from "../../lib/tree";
import { showReferences } from "../../lib/references";
import { Button } from "../../ui/Button";
import { KeyLink } from "../../ui/KeyLink";
import { Annotations } from "./Annotations";
import styles from "../../ui/Inspector.module.css";
import { bareKey } from "../../lib/keys";

const SCOPE: Partial<Record<Scope, string>> = {
  private: "Private tree",
  semiglobal: "Semi-global tree",
  global: "Global tree",
};

/** A count with the names it has, if any. */
const counted = (n: number, names: string[]) => (names.length ? `${n} (${names.join(", ")})` : String(n));

export function TreeInspector({ uri, tabId, copy }: { uri: string; tabId: string; copy?: string }) {
  const { key, owner } = treeRef(uri);
  const t = useTree(uri).data;
  const sima = useSource(key, "sima", owner).data;
  const selected = useSelectedNodes(tabId, key);
  const variable = useSelectedTarget(tabId, key);
  const graph = useGraph(key, owner, copy ?? null, selected.length > 0);
  // The first selected node, as the annotations take it.
  const node = selected.length ? graph.data?.nodes[Math.min(...selected)] : undefined;
  if (!t) return null;
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{t.name ?? bareKey(t.key)}</h3>
        <div className={styles.sub}>
          {SCOPE[t.scope] ?? "Tree"}
          {t.library?.name ? `, ${t.library.name}` : ""}
        </div>
      </div>
      <dl className={styles.props}>
        <dt>Key</dt>
        <dd className={styles.code}>{bareKey(t.key)}</dd>
        {t.scope !== "private" && (
          <>
            <dt>Read for</dt>
            <dd>{owner ? <span className={styles.code}>{owner}</span> : "All users"}</dd>
          </>
        )}
        {t.objects.length > 0 && (
          <>
            <dt>Objects</dt>
            <dd>
              {t.objects.map((o, i) => (
                <span key={o.key}>
                  {i > 0 && ", "}
                  <KeyLink named={o} />
                </span>
              ))}
            </dd>
          </>
        )}
        <dt>Nodes</dt>
        <dd>{t.nodes}</dd>
        <dt>Params</dt>
        <dd>{counted(t.args, t.param_names)}</dd>
        <dt>Locals</dt>
        <dd>{counted(t.locals, t.local_names)}</dd>
        <dt>Pack</dt>
        <dd>
          {t.layer === "game" ? t.pack : "User content"}
          {t.copies > 1 && `, ${t.copies} live copies`}
        </dd>
      </dl>
      <div>
        <Button icon="search" title="References (X)" onClick={() => showReferences(t.key)}>
          References
        </Button>
      </div>
      {node && <NodeDetail node={node} tabId={tabId} treeKey={key} />}
      {sima && sima.origin !== "project" && (
        <Annotations source={sima} node={selected.length ? Math.min(...selected) : undefined} variable={variable} />
      )}
    </div>
  );
}
