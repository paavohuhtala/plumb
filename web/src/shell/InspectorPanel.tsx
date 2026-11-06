import { entityKind } from "../lib/keys";
import { useEditors } from "../lib/editors";
import { href, isObjectPart } from "../route";
import { SidePanel } from "../ui/SidePanel";
import { ObjectInspector } from "../views/catalog/ObjectInspector";
import { EntryInspector } from "../views/package/EntryInspector";
import styles from "../ui/Inspector.module.css";
import { InteractionInspector, ObjectPageInspector } from "../views/object/ObjectPageInspector";
import { LuaInspector } from "../views/lua/LuaInspector";
import { ResourceInspector } from "../views/resource/ResourceInspector";
import { TreeInspector } from "../views/tree/TreeInspector";
import { Note } from "../ui/Note";

/** The inspector: details of what is picked in the focused tab, or of the object or tree it shows. */
export function InspectorPanel() {
  const item = useEditors((s) => {
    const { picked, focused } = s;
    return picked && focused && picked.tabId === focused.tabId && picked.at === href(focused.route)
      ? picked.item
      : undefined;
  });
  const route = useEditors((s) => s.focused?.route);
  const tabId = useEditors((s) => s.focused?.tabId);
  const kind = route?.view === "resource" ? entityKind(route.key) : undefined;
  const object = route?.view === "resource" && kind === "object" ? route : undefined;
  const tree = route?.view === "resource" && kind === "tree" ? route : undefined;
  return (
    <SidePanel title="Inspector" side="right">
      {item?.kind === "object" && <ObjectInspector object={item.object} />}
      {item?.kind === "interaction" && <InteractionInspector object={item.object} interaction={item.interaction} />}
      {item?.kind === "lua" && <LuaInspector owner={item.owner} fn={item.fn} />}
      {!item && object && (
        <ObjectPageInspector uri={object.key} part={isObjectPart(object.part) ? object.part : undefined} />
      )}
      {!item && tree && tabId && <TreeInspector uri={tree.key} tabId={tabId} copy={tree.copy} />}
      {!item && route?.view === "resource" && kind === "resource" && <ResourceInspector resourceKey={route.key} />}
      {item?.kind === "entry" && <EntryInspector entry={item.entry} />}
      {!item && route?.view !== "resource" && (
        <Note className={styles.empty}>Select something to see its details.</Note>
      )}
    </SidePanel>
  );
}
