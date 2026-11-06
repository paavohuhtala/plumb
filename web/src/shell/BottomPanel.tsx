import { describe, useDaemonEvents } from "../lib/events";
import { useLayout, type BottomTab } from "../lib/layout";
import { IconButton } from "../ui/IconButton";
import { ReferencesPanel } from "../views/references/ReferencesPanel";
import { Problems } from "../views/problems/Problems";
import styles from "./BottomPanel.module.css";

const tabs: { tab: BottomTab; title: string }[] = [
  { tab: "problems", title: "Problems" },
  { tab: "references", title: "References" },
  { tab: "output", title: "Output" },
];

function Output() {
  const log = useDaemonEvents((s) => s.log);
  return (
    <div className={styles.log}>
      {log.map((l) => (
        <div key={l.id}>
          <time>{l.at.toLocaleTimeString()}</time> {describe(l.event)}
        </div>
      ))}
    </div>
  );
}

export function BottomPanel() {
  const current = useLayout((s) => s.bottomTab);
  return (
    <section className={styles.bottom} aria-label="Bottom panel">
      <div className={styles.tabs} role="tablist">
        {tabs.map((t) => (
          <button
            key={t.tab}
            type="button"
            role="tab"
            className={styles.tab}
            aria-selected={current === t.tab}
            onClick={() => useLayout.getState().setBottomTab(t.tab)}
          >
            {t.title}
          </button>
        ))}
        <span className={styles.grow} />
        <IconButton icon="x" label="Close panel" onClick={() => useLayout.getState().setOpen("bottom", false)} />
      </div>
      <div className={styles.body} role="tabpanel">
        {current === "problems" && <Problems />}
        {current === "references" && <ReferencesPanel />}
        {current === "output" && <Output />}
      </div>
    </section>
  );
}
