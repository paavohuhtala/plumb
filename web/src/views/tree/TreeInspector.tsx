// The inspector beside a tree page: what the tree is, where it lives and who it is read for.
import { useTree } from "../../lib/queries";
import { treeRef } from "../../lib/tree";
import { KeyLink } from "../object/links";
import styles from "../../ui/Inspector.module.css";

const SCOPE: Record<string, string> = {
  private: "Private tree",
  semiglobal: "Semi-global tree",
  global: "Global tree",
};

/** A count with the names it has, if any. */
const counted = (n: number, names: string[]) => (names.length ? `${n} (${names.join(", ")})` : String(n));

export function TreeInspector({ uri }: { uri: string }) {
  const { owner } = treeRef(uri);
  const t = useTree(uri).data;
  if (!t) return null;
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{t.name ?? t.key.replace(/^plumb:/, "")}</h3>
        <div className={styles.sub}>
          {SCOPE[t.scope] ?? "Tree"}
          {t.library?.name ? `, ${t.library.name}` : ""}
        </div>
      </div>
      <dl className={styles.props}>
        <dt>Key</dt>
        <dd className={styles.code}>{t.key.replace(/^plumb:/, "")}</dd>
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
    </div>
  );
}
