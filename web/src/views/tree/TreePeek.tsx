// A peek at a called tree, shown on hover over its name: what it is, its parameters and its size.
import type { Scope } from "../../api/Scope";
import { useTree } from "../../lib/queries";
import styles from "./CodeView.module.css";
import { bareKey } from "../../lib/keys";

const SCOPE: Partial<Record<Scope, string>> = { private: "Private", semiglobal: "Semi-global", global: "Global" };

export function TreePeek({ target }: { target: string }) {
  const tree = useTree(target);
  const t = tree.data;
  if (tree.error) return <div className={styles.peekSub}>{tree.error.message}</div>;
  if (!t) return <div className={styles.peekSub}>Loading</div>;
  const params = t.param_names.length ? t.param_names.join(", ") : String(t.args);
  return (
    <>
      <div className={styles.peekName}>{t.name ?? bareKey(t.key)}</div>
      <div className={styles.peekSub}>
        {SCOPE[t.scope] ?? "Tree"} {t.key.split("/").pop()}
        {t.library?.name ? `, ${t.library.name}` : ""}
      </div>
      <dl className={styles.peekFacts}>
        <dt>Params</dt>
        <dd>{t.args ? params : "None"}</dd>
        <dt>Nodes</dt>
        <dd>{t.nodes}</dd>
      </dl>
    </>
  );
}
