// The Documentation sidebar's reference pages, a row each; the page the focused tab shows is marked.
import { useEditors } from "../lib/editors";
import { navigate } from "../route";
import { QueryState } from "../ui/Note";
import { Tree } from "../ui/Tree";
import { useDocs } from "../views/docs/docs";
import styles from "../ui/Tree.module.css";

/** The pages whose id starts with `prefix`, or the one page `prefix` names. */
export function DocsTree({ prefix }: { prefix: string }) {
  const docs = useDocs();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "docs" ? route.page : undefined;
  if (docs.isPending || docs.error) return <QueryState query={docs} className={styles.note} />;
  const pages = docs.data.PAGES.filter((p) => p.id === prefix || p.id.startsWith(`${prefix}/`));
  return (
    <Tree
      label={prefix}
      nodes={pages.map((p) => ({
        id: p.id,
        label: p.title,
        current: current === p.id,
        onActivate: () => navigate({ view: "docs", page: p.id }),
      }))}
    />
  );
}
