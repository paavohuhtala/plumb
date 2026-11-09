// The editor area: tabsets of routes. Drag a tab to an edge to split; double-click the preview tab to keep it.
import { lazy, Suspense, useCallback, useEffect, useRef } from "react";
import { Separator, TabCloseButton, Workspace, type Orientation, type TabRenderProps } from "react-resizable-panels";
import { entityKind, keyTitle } from "../lib/keys";
import {
  attachWorkspace,
  closeTab,
  initialModel,
  modelChanged,
  pinTab,
  refreshFocus,
  savedModel,
  useEditors,
  type EditorTab,
  type TabData,
} from "../lib/editors";
import { categoryName } from "../lib/catalog";
import { useCatalog, useObject, usePacks, useTree } from "../lib/queries";
import { href, isObjectPart, isResourcePart, isTreePart, type Route } from "../route";
import { LOOSE } from "../views/mods/mods";
import { ErrorBoundary } from "../ui/ErrorBoundary";
import { Note } from "../ui/Note";
import { Icon, type IconName } from "../ui/Icon";
import { useDocs } from "../views/docs/docs";
import styles from "./EditorArea.module.css";

// The views load when a tab first shows one, so the page starts with the shell alone.
const PackagePage = lazy(() => import("../views/package/PackagePage").then((m) => ({ default: m.PackagePage })));
const ResourcePage = lazy(() => import("../views/resource/ResourcePage").then((m) => ({ default: m.ResourcePage })));
const HomePage = lazy(() => import("../views/home/HomePage").then((m) => ({ default: m.HomePage })));
const TreePage = lazy(() => import("../views/tree/TreePage").then((m) => ({ default: m.TreePage })));
const CatalogView = lazy(() => import("../views/catalog/CatalogView").then((m) => ({ default: m.CatalogView })));
const DiffPage = lazy(() => import("../views/diff/DiffPage").then((m) => ({ default: m.DiffPage })));
const DocsPage = lazy(() => import("../views/docs/DocsPage").then((m) => ({ default: m.DocsPage })));
const LuaPage = lazy(() => import("../views/lua/LuaPage").then((m) => ({ default: m.LuaPage })));
const PackPage = lazy(() => import("../views/pack/PackPage").then((m) => ({ default: m.PackPage })));
const ModsPage = lazy(() => import("../views/mods/ModsPage").then((m) => ({ default: m.ModsPage })));
const ViewerPage = lazy(() => import("../views/viewer/ViewerPage").then((m) => ({ default: m.ViewerPage })));
const ObjectPage = lazy(() => import("../views/object/ObjectPage").then((m) => ({ default: m.ObjectPage })));

const defaultModel = savedModel() ?? initialModel();

function useTitle(route: Route): { title: string; icon: IconName } {
  const kind = route.view === "resource" ? entityKind(route.key) : undefined;
  const key = route.view === "resource" ? route.key : "";
  const object = useObject(key, kind === "object");
  const viewed = useObject(route.view === "viewer" ? route.key : "", route.view === "viewer");
  const tree = useTree(key, kind === "tree");
  const catalog = useCatalog(route.view === "catalog");
  const docs = useDocs(route.view === "docs" && !!route.page);
  const packs = usePacks();
  switch (route.view) {
    case "home":
      return { title: "Your game", icon: "folder" };
    case "docs":
      return { title: docs.data?.PAGES.find((p) => p.id === route.page)?.title ?? "Documentation", icon: "book" };
    case "catalog":
      return { title: categoryName(catalog.data, route.path), icon: "grid" };
    case "package":
      return { title: route.path.split("/").pop() ?? route.path, icon: "file" };
    case "pack":
      return { title: packs.data?.find((p) => p.code === route.code)?.name ?? route.code, icon: "box" };
    case "lua":
      return { title: "Lua API", icon: "cmd" };
    case "diff":
      return { title: "Compare", icon: "diff" };
    case "mods":
      return {
        title: route.folder
          ? route.folder === LOOSE
            ? "Mods outside folders"
            : (route.folder.split("/").pop() ?? "Mods")
          : "Mods",
        icon: "box",
      };
    case "viewer":
      return { title: `${viewed.data?.name ?? viewed.data?.definition ?? keyTitle(route.key)} in 3D`, icon: "view3d" };
    case "resource":
      if (kind === "object")
        return { title: object.data?.name ?? object.data?.definition ?? keyTitle(key), icon: "obj" };
      if (kind === "tree") return { title: tree.data?.name ?? keyTitle(key), icon: "code" };
      return { title: keyTitle(key), icon: "text" };
  }
}

function Tab({ tab, props }: { tab: EditorTab; props: TabRenderProps }) {
  const { title, icon } = useTitle(tab.data.route);
  const focused = useEditors((s) => s.focused?.tabId === tab.id);
  return (
    // The Workspace's props give the element its tab role and roving tabIndex, which the rule can't see.
    // oxlint-disable-next-line jsx-a11y/no-static-element-interactions
    <div
      {...props}
      className={[props.className, styles.tab].join(" ")}
      data-tab-id={tab.id}
      data-preview={tab.data.preview || undefined}
      data-focused={focused || undefined}
      title={title}
      onDoubleClick={() => pinTab(tab)}
      // Middle click closes, as in VS Code; stopping the press keeps the browser from starting to autoscroll.
      onMouseDown={(e) => {
        if (e.button === 1) e.preventDefault();
      }}
      onAuxClick={(e) => {
        if (e.button === 1) closeTab(tab);
      }}
    >
      <Icon name={icon} size={14} />
      <span className={styles.title}>{title}</span>
      <TabCloseButton className={styles.close} aria-label={`Close ${title}`}>
        <Icon name="x" size={12} />
      </TabCloseButton>
    </div>
  );
}

function DragPreview({ tab }: { tab: EditorTab }) {
  const { title, icon } = useTitle(tab.data.route);
  return (
    <span className={styles.preview}>
      <Icon name={icon} size={14} />
      {title}
    </span>
  );
}

function TabContent({ tab }: { tab: EditorTab }) {
  return (
    <div className={styles.content}>
      <ErrorBoundary name="This tab" resetKey={href(tab.data.route)}>
        <Suspense fallback={<Note kind="loading">Loading</Note>}>
          <TabView tab={tab} />
        </Suspense>
      </ErrorBoundary>
    </div>
  );
}

function TabView({ tab }: { tab: EditorTab }) {
  const route = tab.data.route;
  const kind = route.view === "resource" ? entityKind(route.key) : undefined;
  const page = kind === "object" || kind === "tree";
  return (
    <>
      {route.view === "catalog" && (
        // Unkeyed, so the filter and sort stay when a breadcrumb widens the list.
        <CatalogView tabId={tab.id} path={route.path} />
      )}
      {route.view === "resource" && kind === "object" && (
        <ObjectPage
          key={route.key}
          tabId={tab.id}
          uri={route.key}
          part={isObjectPart(route.part) ? route.part : undefined}
        />
      )}
      {route.view === "resource" && kind === "tree" && (
        <TreePage
          key={route.key}
          tabId={tab.id}
          uri={route.key}
          part={isTreePart(route.part) ? route.part : undefined}
          copy={route.copy}
        />
      )}
      {route.view === "docs" && <DocsPage route={route} />}
      {route.view === "lua" && <LuaPage tabId={tab.id} at={route.at} />}
      {route.view === "diff" && <DiffPage key={href(route)} a={route.a} b={route.b} />}
      {route.view === "mods" && (
        <ModsPage show={route.show} group={route.group} folder={route.folder} only={route.only} />
      )}
      {route.view === "home" && <HomePage />}
      {route.view === "viewer" && <ViewerPage key={route.key} uri={route.key} />}
      {route.view === "resource" && !page && (
        <ResourcePage
          key={route.key}
          resourceKey={route.key}
          part={isResourcePart(route.part) ? route.part : undefined}
        />
      )}
      {route.view === "package" && <PackagePage key={route.path} tabId={tab.id} path={route.path} tab={route.tab} />}
      {route.view === "pack" && <PackPage key={route.code} code={route.code} tab={route.tab} />}
    </>
  );
}

function Empty() {
  return (
    <div className={styles.empty}>
      <p>
        Open something from the browser, or find it with <kbd>Ctrl P</kbd>
      </p>
    </div>
  );
}

export function EditorArea() {
  const renderTab = useCallback((tab: EditorTab, props: TabRenderProps) => <Tab tab={tab} props={props} />, []);
  const renderTabContent = useCallback((tab: EditorTab) => <TabContent tab={tab} />, []);
  const renderDragPreview = useCallback((tab: EditorTab) => <DragPreview tab={tab} />, []);
  const renderSeparator = useCallback(
    (orientation: Orientation) => <Separator className={styles.separator} data-orientation={orientation} />,
    [],
  );
  // Clicking or focusing into another tabset moves the focus without changing the model.
  const area = useRef<HTMLElement>(null);
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.addEventListener("pointerup", refreshFocus);
    el.addEventListener("focusin", refreshFocus);
    return () => {
      el.removeEventListener("pointerup", refreshFocus);
      el.removeEventListener("focusin", refreshFocus);
    };
  }, []);
  return (
    <main className={styles.main}>
      <h1 className="visually-hidden">PlumbEd</h1>
      <section ref={area} className={styles.area} aria-label="Editors">
        <Workspace<TabData>
          id="editors"
          className={styles.workspace}
          classNames={{
            tabset: styles.tabset,
            header: styles.header,
            tabList: styles.tabList,
            tabPanels: styles.panels,
            tabContent: styles.tabContent,
            dropIndicator: styles.drop,
            dragPreview: styles.dragPreview,
          }}
          defaultModel={defaultModel}
          workspaceRef={attachWorkspace}
          onModelChanged={modelChanged}
          renderTab={renderTab}
          renderTabContent={renderTabContent}
          renderDragPreview={renderDragPreview}
          renderEmptyTabset={() => <Empty />}
          renderSeparator={renderSeparator}
          hiddenTabBehavior="activity"
          tabRemovalSelectionBehavior="recent"
          tabsetMinWidth="240px"
          tabsetMinHeight="120px"
        />
      </section>
    </main>
  );
}
