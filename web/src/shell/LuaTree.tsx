// The Browser's Lua API: the global functions, then the namespace tables and classes. A name opens the API at it.
import type { LuaOwner } from "../api/LuaOwner";
import { useEditors } from "../lib/editors";
import { useLua } from "../lib/queries";
import { navigate } from "../route";
import { ownerAnchor, ownerTitle } from "../views/lua/lua";
import styles from "../ui/Tree.module.css";
import { QueryState } from "../ui/Note";
import { Tree, type TreeNode } from "../ui/Tree";

const leaf = (owner: LuaOwner, current: string | undefined): TreeNode => ({
  id: ownerAnchor(owner),
  label: ownerTitle(owner),
  count: owner.functions.length,
  current: current === ownerAnchor(owner),
  onActivate: () => navigate({ view: "lua", at: ownerAnchor(owner) }),
});

const group = (title: string, owners: LuaOwner[], current: string | undefined): TreeNode => ({
  id: `group:${title}`,
  label: title,
  count: owners.length,
  open: owners.some((o) => ownerAnchor(o) === current),
  children: owners.map((o) => leaf(o, current)),
});

export function LuaTree() {
  const lua = useLua();
  const route = useEditors((s) => s.focused?.route);
  const current = route?.view === "lua" ? route.at : undefined;
  if (lua.isPending || lua.error) return <QueryState query={lua} className={styles.note} />;
  const of = (kind: string) =>
    lua.data.owners.filter((o) => o.kind === kind).toSorted((a, b) => a.name.localeCompare(b.name));
  return (
    <Tree
      label="Lua API"
      nodes={[
        ...of("global").map((o) => leaf(o, current)),
        group("Namespaces", of("namespace"), current),
        group("Classes", of("class"), current),
      ]}
    />
  );
}
