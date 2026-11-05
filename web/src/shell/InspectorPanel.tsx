import { useEditors } from "../lib/editors";
import { SidePanel } from "../ui/SidePanel";
import { Inspector } from "../views";

/** The inspector: details of what is picked in the focused tab. */
export function InspectorPanel() {
  const entry = useEditors((s) => (s.picked && s.picked.tabId === s.focused?.tabId ? s.picked.entry : undefined));
  return (
    <SidePanel title="Inspector" side="right">
      <Inspector entry={entry} />
    </SidePanel>
  );
}
