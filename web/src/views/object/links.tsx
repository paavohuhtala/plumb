// Links from an object's parts to the resources and trees they name.
import type { Named } from "../../api/Named";
import type { TreeLink } from "../../api/TreeLink";
import { treeFor } from "../../lib/tree";
import { navigate } from "../../route";
import styles from "./links.module.css";
import { hex } from "../../lib/format";
import { bareKey } from "../../lib/keys";

export function KeyLink({ named }: { named: Named }) {
  return (
    <button type="button" className={styles.link} onClick={() => navigate({ view: "resource", key: named.key })}>
      {named.name ?? bareKey(named.key)}
    </button>
  );
}

/** The tree an interaction or event of the object in group `owner` runs, or why there is none to open. */
export function TreeLinkView({ link, owner }: { link: TreeLink | null; owner: string }) {
  if (!link) return <span className={styles.dim}>None</span>;
  if (!link.tree) return <span className={styles.dim}>{hex(link.instance)}, not loaded</span>;
  return <KeyLink named={{ ...link.tree, key: treeFor(link.tree.key, owner) }} />;
}
