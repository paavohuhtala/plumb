import { useDaemonEvents } from "../lib/events";
import { useEditors } from "../lib/editors";
import { useLayout } from "../lib/layout";
import { useGraph, useMods, useStatus } from "../lib/queries";
import { entityKind } from "../lib/keys";
import { useSelectedNodes } from "../lib/selection";
import { treeRef } from "../lib/tree";
import { navigate } from "../route";
import { Icon } from "../ui/Icon";
import { useConflictSummary } from "../views/problems/ModProblems";
import { countText, useFocusedProblems } from "../views/problems/Problems";
import { LanguageMenu } from "./LanguageMenu";
import styles from "./StatusBar.module.css";
import { count } from "../lib/format";

/** The nodes selected in the focused tree, with what a single one runs; nothing elsewhere or without a selection. */
function NodeSelection() {
  const focused = useEditors((e) => e.focused);
  const tree = focused?.route.view === "resource" && entityKind(focused.route.key) === "tree" ? focused.route : null;
  const { key, owner } = treeRef(tree?.key ?? "");
  const nodes = useSelectedNodes(focused?.tabId ?? "", key);
  const graph = useGraph(key, owner, tree?.copy ?? null, !!tree && nodes.length === 1);
  if (!tree || !nodes.length) return null;
  if (nodes.length > 1) return <span>{count(nodes.length, "node")}</span>;
  const runs = graph.data?.nodes[nodes[0]]?.runs;
  return (
    <span>
      Node {nodes[0]}
      {runs && `, ${runs}`}
    </span>
  );
}

export function StatusBar() {
  const connected = useDaemonEvents((s) => s.connected);
  const status = useStatus();
  const s = status.data;
  const problems = useFocusedProblems();
  const conflicts = useConflictSummary();
  const route = useEditors((e) => e.focused?.route);
  const mods = useMods();
  const onMods =
    route?.view === "mods" || (route?.view === "package" && !!mods.data?.packages.some((p) => p.path === route.path));
  return (
    <footer className={styles.status}>
      <span className={connected ? styles.live : undefined}>
        <Icon name={connected ? "check" : "err"} size={13} />
        {connected ? "Connected" : "Not connected"}
      </span>
      <button type="button" onClick={() => useLayout.getState().setBottomTab("output")}>
        {s?.indexing ? "Indexing" : "Index up to date"}
      </button>
      {problems && (
        <button type="button" onClick={() => useLayout.getState().setBottomTab("problems")}>
          <Icon name={problems.length ? "info" : "check"} size={13} />
          {countText(problems)}
        </button>
      )}
      {conflicts && (
        // The Problems panel lists them for a Mods tab or a mod's page; anywhere else the button goes to the Conflicts view.
        <button
          type="button"
          onClick={() =>
            onMods ? useLayout.getState().setBottomTab("problems") : navigate({ view: "mods", show: "conflicts" })
          }
        >
          <Icon name={conflicts.problems ? "alert" : "check"} size={13} />
          {conflicts.text}
        </button>
      )}
      <NodeSelection />
      <span className={styles.grow} />
      <LanguageMenu />
      {s && (
        <span className={styles.end}>
          {count(s.game_index.packages, "package")}, {count(s.game_index.entries, "resource")}
        </span>
      )}
    </footer>
  );
}
