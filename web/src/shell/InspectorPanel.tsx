import { entityKind } from "../EntityView";
import { useEditors } from "../lib/editors";
import { href } from "../route";
import { SidePanel } from "../ui/SidePanel";
import { Inspector } from "../views";
import { ObjectInspector } from "../views/catalog/ObjectInspector";
import { InteractionInspector, ObjectPageInspector } from "../views/object/ObjectPageInspector";

/** The inspector: details of what is picked in the focused tab, or of the object it shows. */
export function InspectorPanel() {
  const item = useEditors((s) => {
    const { picked, focused } = s;
    return picked && focused && picked.tabId === focused.tabId && picked.at === href(focused.route)
      ? picked.item
      : undefined;
  });
  const route = useEditors((s) => s.focused?.route);
  const object = route?.view === "resource" && entityKind(route.key) === "object" ? route : undefined;
  return (
    <SidePanel title="Inspector" side="right">
      {item?.kind === "object" && <ObjectInspector object={item.object} />}
      {item?.kind === "interaction" && <InteractionInspector object={item.object} interaction={item.interaction} />}
      {!item && object && <ObjectPageInspector uri={object.key} part={object.part} />}
      {(item?.kind === "entry" || (!item && !object)) && (
        <Inspector entry={item?.kind === "entry" ? item.entry : undefined} />
      )}
    </SidePanel>
  );
}
