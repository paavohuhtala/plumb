import { useEditors } from "../lib/editors";
import { href } from "../route";
import { SidePanel } from "../ui/SidePanel";
import { Inspector } from "../views";
import { ObjectInspector } from "../views/catalog/ObjectInspector";

/** The inspector: details of what is picked in the focused tab. */
export function InspectorPanel() {
  const item = useEditors((s) => {
    const { picked, focused } = s;
    return picked && focused && picked.tabId === focused.tabId && picked.at === href(focused.route)
      ? picked.item
      : undefined;
  });
  return (
    <SidePanel title="Inspector" side="right">
      {item?.kind === "object" ? (
        <ObjectInspector object={item.object} />
      ) : (
        <Inspector entry={item?.kind === "entry" ? item.entry : undefined} />
      )}
    </SidePanel>
  );
}
