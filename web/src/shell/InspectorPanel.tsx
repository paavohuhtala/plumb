import { lazy, Suspense } from "react";
import { entityKind } from "../lib/keys";
import { useEditors } from "../lib/editors";
import { href, isObjectPart } from "../route";
import { SidePanel } from "../ui/SidePanel";
import styles from "../ui/Inspector.module.css";
import { Note } from "../ui/Note";

// The inspectors load when something first needs one.
const ObjectInspector = lazy(() =>
  import("../views/catalog/ObjectInspector").then((m) => ({ default: m.ObjectInspector })),
);
const PatternInspector = lazy(() =>
  import("../views/catalog/PatternInspector").then((m) => ({ default: m.PatternInspector })),
);
const EntryInspector = lazy(() =>
  import("../views/package/EntryInspector").then((m) => ({ default: m.EntryInspector })),
);
const LuaInspector = lazy(() => import("../views/lua/LuaInspector").then((m) => ({ default: m.LuaInspector })));
const ResourceInspector = lazy(() =>
  import("../views/resource/ResourceInspector").then((m) => ({ default: m.ResourceInspector })),
);
const TreeInspector = lazy(() => import("../views/tree/TreeInspector").then((m) => ({ default: m.TreeInspector })));
const InteractionInspector = lazy(() =>
  import("../views/object/ObjectPageInspector").then((m) => ({ default: m.InteractionInspector })),
);
const ObjectPageInspector = lazy(() =>
  import("../views/object/ObjectPageInspector").then((m) => ({ default: m.ObjectPageInspector })),
);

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
      <Suspense
        fallback={
          <Note kind="loading" className={styles.empty}>
            Loading
          </Note>
        }
      >
        {item?.kind === "object" && <ObjectInspector object={item.object} />}
        {item?.kind === "pattern" && <PatternInspector pattern={item.pattern} />}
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
      </Suspense>
    </SidePanel>
  );
}
