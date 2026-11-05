// Links from an object's parts to the resources and trees they name.
import type { Named } from "../../api/Named";
import type { TreeLink } from "../../api/TreeLink";
import { treeFor } from "../../lib/tree";
import { navigate } from "../../route";
import styles from "./links.module.css";

export const hex = (n: number, width = 4) => `0x${n.toString(16).toUpperCase().padStart(width, "0")}`;

/** The instance of a key URI, `plumb:TYPE/GROUP/INSTANCE`, as 0x hex. */
export const instanceOf = (key: string) => `0x${key.split("/").pop()!.toUpperCase().padStart(4, "0")}`;

export function KeyLink({ named }: { named: Named }) {
  return (
    <button type="button" className={styles.link} onClick={() => navigate({ view: "resource", key: named.key })}>
      {named.name ?? named.key.replace(/^plumb:/, "")}
    </button>
  );
}

/** The tree an interaction or event of the object in group `owner` runs, or why there is none to open. */
export function TreeLinkView({ link, owner }: { link: TreeLink | null; owner: string }) {
  if (!link) return <span className={styles.dim}>None</span>;
  if (!link.tree) return <span className={styles.dim}>{hex(link.instance)}, not loaded</span>;
  return <KeyLink named={{ ...link.tree, key: treeFor(link.tree.key, owner) }} />;
}
