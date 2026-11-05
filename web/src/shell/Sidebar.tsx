import { useLayout } from "../lib/layout";
import { SidePanel } from "../ui/SidePanel";
import { PackageBrowser } from "./PackageBrowser";

const titles = { browser: "Browser", search: "Search", project: "Project", agents: "Agents" } as const;

export function Sidebar() {
  const view = useLayout((s) => s.sidebar);
  return (
    <SidePanel title={titles[view]} side="left">
      {view === "browser" && <PackageBrowser />}
    </SidePanel>
  );
}
