import { useLayout, type SidebarView } from "../lib/layout";
import type { IconName } from "../ui/Icon";
import { IconButton } from "../ui/IconButton";
import styles from "./ActivityBar.module.css";

// Search, Project and Agents join as their views are built.
const views: { view: SidebarView; icon: IconName; label: string }[] = [
  { view: "browser", icon: "files", label: "Browser" },
  { view: "sources", icon: "box", label: "Sources" },
  { view: "docs", icon: "book", label: "Documentation" },
];

export function ActivityBar() {
  const left = useLayout((s) => s.left);
  const sidebar = useLayout((s) => s.sidebar);
  return (
    <nav className={styles.activity} aria-label="Sidebar views">
      {views.map((v) => (
        <IconButton
          key={v.view}
          size="activity"
          icon={v.icon}
          label={v.label}
          aria-current={left && sidebar === v.view}
          onClick={() => useLayout.getState().showSidebar(v.view)}
        />
      ))}
    </nav>
  );
}
