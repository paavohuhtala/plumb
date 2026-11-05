import { useDaemonEvents } from "../lib/events";
import { useLayout } from "../lib/layout";
import { useStatus } from "../lib/queries";
import { Icon } from "../ui/Icon";
import { LanguageMenu } from "./LanguageMenu";
import styles from "./StatusBar.module.css";

const count = (n: number, one: string) => `${n.toLocaleString()} ${one}${n === 1 ? "" : "s"}`;

export function StatusBar() {
  const connected = useDaemonEvents((s) => s.connected);
  const status = useStatus();
  const s = status.data;
  return (
    <footer className={styles.status}>
      <span className={connected ? styles.live : undefined}>
        <Icon name={connected ? "check" : "err"} size={13} />
        {connected ? "Connected" : "Not connected"}
      </span>
      <button type="button" onClick={() => useLayout.getState().setBottomTab("output")}>
        {s?.indexing ? "Indexing" : "Index up to date"}
      </button>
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
