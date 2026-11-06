import { Tabs } from "@base-ui/react/tabs";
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
    <Tabs.Root
      render={<section aria-label="Bottom panel" />}
      className={styles.bottom}
      value={current}
      onValueChange={(tab: BottomTab) => useLayout.getState().setBottomTab(tab)}
    >
      <div className={styles.tabs}>
        <Tabs.List className={styles.list}>
          {tabs.map((t) => (
            <Tabs.Tab key={t.tab} value={t.tab} className={styles.tab}>
              {t.title}
            </Tabs.Tab>
          ))}
        </Tabs.List>
        <IconButton icon="x" label="Close panel" onClick={() => useLayout.getState().setOpen("bottom", false)} />
      </div>
      <Tabs.Panel value="problems" className={styles.body}>
        <Problems />
      </Tabs.Panel>
      <Tabs.Panel value="references" className={styles.body}>
        <ReferencesPanel />
      </Tabs.Panel>
      <Tabs.Panel value="output" className={styles.body}>
        <Output />
      </Tabs.Panel>
    </Tabs.Root>
  );
}
