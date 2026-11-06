import { useDaemonEvents } from "../lib/events";
import { useEditors } from "../lib/editors";
import { useLayout } from "../lib/layout";
import { useStatus } from "../lib/queries";
import { Icon } from "../ui/Icon";
import { modProblemText, useModProblems } from "../views/mods/ModProblems";
import { countText, useFocusedProblems } from "../views/tree/Problems";
import { LanguageMenu } from "./LanguageMenu";
import styles from "./StatusBar.module.css";

const count = (n: number, one: string) => `${n.toLocaleString("en-US")} ${one}${n === 1 ? "" : "s"}`;

export function StatusBar() {
  const connected = useDaemonEvents((s) => s.connected);
  const status = useStatus();
  const s = status.data;
  const problems = useFocusedProblems();
  const modProblems = useModProblems(useEditors((e) => e.focused?.route));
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
      {modProblems?.items && (
        <button type="button" onClick={() => useLayout.getState().setBottomTab("problems")}>
          <Icon name={modProblems.items.length ? "alert" : "check"} size={13} />
          {modProblemText(modProblems.items)}
        </button>
      )}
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
