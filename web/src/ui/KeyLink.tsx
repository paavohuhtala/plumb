// Links to the resources and trees a page names.
import type { Named } from "../api/Named";
import type { TreeLink } from "../api/TreeLink";
import { treeFor } from "../lib/tree";
import { navigate } from "../route";
import styles from "./KeyLink.module.css";
import { hex } from "../lib/format";
import { LinkButton } from "./LinkButton";
import { KeyId } from "./TypeName";

export function KeyLink({ named }: { named: Named }) {
  return (
    <LinkButton onClick={() => navigate({ view: "resource", key: named.key })}>
      {named.name ?? <KeyId id={named.key} />}
    </LinkButton>
  );
}

/** The tree an interaction or event of the object in group `owner` runs, or why there is none to open. */
export function TreeLinkView({ link, owner }: { link: TreeLink | null; owner: string }) {
  if (!link) return <span className={styles.dim}>None</span>;
  if (!link.tree) return <span className={styles.dim}>{hex(link.instance)}, not loaded</span>;
  return <KeyLink named={{ ...link.tree, key: treeFor(link.tree.key, owner) }} />;
}
