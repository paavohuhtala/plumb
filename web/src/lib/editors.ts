// The editor area: tabs of routes in a Workspace of tabsets, the URL that follows the focused tab, and back and
// forward over the browser's history. The Workspace owns the layout model; this module drives it through its
// imperative handle and mirrors what the rest of the UI needs (the focused tab) into a store.
import { create } from "zustand";
import type {
  TabNode,
  TabsetNode,
  WorkspaceImperativeHandle,
  WorkspaceModel,
  WorkspaceNode,
} from "react-resizable-panels";
import { href, isPart, parse, sameTab, setOpener, type OpenOptions, type Route } from "../route";
import type { Entry } from "../api/Entry";
import type { Interaction } from "../api/Interaction";
import type { LuaFunction } from "../api/LuaFunction";
import type { LuaOwner } from "../api/LuaOwner";
import type { Object as GameObject } from "../api/Object";
import type { ObjectSummary } from "../api/ObjectSummary";

/** A tab shows a route. The preview tab is replaced by the next route opened; any other tab stays. */
export type TabData = { route: Route; preview: boolean };
export type EditorTab = TabNode<TabData>;
export type EditorModel = WorkspaceModel<TabData>;
type Handle = WorkspaceImperativeHandle<TabData>;

type Editors = {
  /** The selected tab of the tabset last interacted with. */
  focused: { tabId: string; route: Route } | undefined;
  /** The open tabs' ids, in no particular order. */
  tabIds: readonly string[];
  canBack: boolean;
  canForward: boolean;
  /** What is picked in a tab's list, for the inspector, while the tab shows the route it was picked in. */
  picked: { tabId: string; at: string; item: Picked } | undefined;
  pick: (tabId: string, route: Route, item: Picked) => void;
};

/** A package entry, a catalog object, an object's interaction or a Lua function, picked in a list. */
export type Picked =
  | { kind: "entry"; entry: Entry }
  | { kind: "lua"; owner: LuaOwner; fn: LuaFunction }
  | { kind: "object"; object: ObjectSummary }
  | { kind: "interaction"; object: GameObject; interaction: Interaction };

/** What is picked in tab `tabId` while it shows `route`, if it is of `kind`. */
export function usePicked<K extends Picked["kind"]>(
  tabId: string,
  route: Route,
  kind: K,
): Extract<Picked, { kind: K }> | undefined {
  const at = href(route);
  return useEditors((s) => {
    const p = s.picked;
    return p?.tabId === tabId && p.at === at && p.item.kind === kind
      ? (p.item as Extract<Picked, { kind: K }>)
      : undefined;
  });
}

export const useEditors = create<Editors>()((set) => ({
  focused: undefined,
  tabIds: [],
  canBack: false,
  canForward: false,
  picked: undefined,
  pick: (tabId, route, item) => set({ picked: { tabId, at: href(route), item } }),
}));

const STORAGE_KEY = "plumbed-editors";

let handle: Handle | null = null;
let pending: { route: Route; options?: OpenOptions } | undefined;
let focusRequest: string | undefined;
let serial = 0;
// Position in the browser's history among this session's entries, kept in `history.state`.
let navIndex = 0;
let navLength = 1;

const newTabId = () => `tab-${Date.now().toString(36)}-${serial++}`;

function tabsets(node: WorkspaceNode<TabData>): TabsetNode<TabData>[] {
  return node.type === "tabset" ? [node] : node.children.flatMap(tabsets);
}

function isRoute(value: unknown): value is Route {
  if (typeof value !== "object" || value === null || !("view" in value)) return false;
  const r = value as Record<string, unknown>;
  return (
    r.view === "home" ||
    r.view === "docs" ||
    ((r.view === "package" || r.view === "catalog") && typeof r.path === "string") ||
    (r.view === "lua" && (r.at === undefined || typeof r.at === "string")) ||
    (r.view === "diff" && typeof r.a === "string" && typeof r.b === "string") ||
    (r.view === "mods" &&
      (r.path === undefined || typeof r.path === "string") &&
      (r.show ?? "conflicts") === "conflicts") ||
    (r.view === "resource" && typeof r.key === "string" && (r.part === undefined || isPart(r.part)))
  );
}

/** The saved layout, if there is one whose tabs all hold routes. */
export function savedModel(): EditorModel | undefined {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return undefined;
    const model = JSON.parse(raw) as EditorModel;
    const ok = model.version === 1 && tabsets(model.root).every((s) => s.tabs.every((t) => isRoute(t.data?.route)));
    return ok ? model : undefined;
  } catch {
    return undefined;
  }
}

/** A single tabset showing the address the page was opened at. */
export function initialModel(): EditorModel {
  return {
    version: 1,
    root: {
      type: "tabset",
      id: "main",
      tabs: [{ id: newTabId(), data: { route: parse(location.pathname, location.search), preview: true } }],
    },
  };
}

function save(model: EditorModel) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(model));
  } catch {
    // Without storage the layout lasts until reload.
  }
}

function focusedTab(h: Handle): EditorTab | undefined {
  const all = tabsets(h.getModel().root);
  const active = all.find((s) => s.id === h.getActiveTabsetId()) ?? all[0];
  return active?.tabs.find((t) => t.id === active.selectedId) ?? active?.tabs[0];
}

/** Points the URL at the focused tab: a new history entry when it changed, unless the history itself moved. */
function syncUrl() {
  const focused = useEditors.getState().focused;
  const target = focused ? href(focused.route) : "/";
  if (target !== location.pathname + location.search) {
    navIndex += 1;
    navLength = navIndex + 1;
    history.pushState({ i: navIndex }, "", target);
  }
  useEditors.setState({ canBack: navIndex > 0, canForward: navIndex < navLength - 1 });
}

function open(route: Route, options: OpenOptions = {}) {
  const h = handle;
  if (!h) {
    pending = { route, options };
    return;
  }
  const all = tabsets(h.getModel().root);
  const tabset = all.find((s) => s.id === h.getActiveTabsetId()) ?? all[0];
  if (!tabset) return;
  if (options.side) {
    const tab = { id: newTabId(), data: { route, preview: false } };
    const beside = all[all.indexOf(tabset) + 1] ?? all.find((s) => s !== tabset);
    if (beside) {
      h.addTab(tab, { tabsetId: beside.id });
    } else {
      h.addTab(tab, { tabsetId: tabset.id });
      h.moveTab(tab.id, { region: "right", tabsetId: tabset.id });
    }
    focusRequest = tab.id;
    return;
  }
  // A tab showing the same thing, perhaps another view of it, switches to the route.
  const existing = options.newTab ? undefined : tabset.tabs.find((t) => sameTab(t.data.route, route));
  if (existing) {
    if (href(existing.data.route) !== href(route)) h.updateTab(existing.id, { data: { ...existing.data, route } });
    h.selectTab(existing.id);
    return;
  }
  const preview = options.newTab ? undefined : tabset.tabs.find((t) => t.data.preview);
  if (preview) {
    h.updateTab(preview.id, { data: { route, preview: true } });
    h.selectTab(preview.id);
  } else {
    h.addTab({ id: newTabId(), data: { route, preview: !options.newTab } }, { tabsetId: tabset.id });
  }
}

setOpener(open);

/** The tab element to focus next, when opening a route moved to another editor group (the Workspace makes the
 *  group a tab is focused in the active one). */
export function takeFocusRequest(): HTMLElement | null {
  const id = focusRequest;
  focusRequest = undefined;
  return id ? document.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(id)}"]`) : null;
}

/** Shows another route in a tab, such as the same tree for another owner, even where it would otherwise open a
 *  tab of its own. */
export function retarget(tabId: string, route: Route) {
  const tab =
    handle &&
    tabsets(handle.getModel().root)
      .flatMap((s) => s.tabs)
      .find((t) => t.id === tabId);
  if (tab) handle!.updateTab(tab.id, { data: { ...tab.data, route } });
}

/** Keeps a tab open: it stops being the preview tab. */
export function pinTab(tab: EditorTab) {
  if (tab.data.preview) handle?.updateTab(tab.id, { data: { ...tab.data, preview: false } });
}

export function closeTab(tab: EditorTab) {
  handle?.closeTab(tab.id);
}

export function goBack() {
  if (navIndex > 0) history.back();
}

export function goForward() {
  if (navIndex < navLength - 1) history.forward();
}

/** Connects the Workspace once it mounts; called with null when it unmounts. */
export function attachWorkspace(h: Handle | null) {
  handle = h;
  if (!h) return;
  const start = history.state as { i?: number } | null;
  navIndex = start?.i ?? 0;
  navLength = navIndex + 1;
  history.replaceState({ i: navIndex }, "", location.pathname + location.search + location.hash);
  const route = parse(location.pathname, location.search);
  if (route.view !== "home") open(route);
  if (pending) {
    open(pending.route, pending.options);
    pending = undefined;
  }
  modelChanged(h.getModel());
}

/** Called by the Workspace after every change: saves the layout and follows the focused tab. */
export function modelChanged(model: EditorModel) {
  save(model);
  const ids = tabsets(model.root).flatMap((s) => s.tabs.map((t) => t.id));
  if (ids.join() !== useEditors.getState().tabIds.join()) {
    const picked = useEditors.getState().picked;
    useEditors.setState({ tabIds: ids, picked: picked && ids.includes(picked.tabId) ? picked : undefined });
  }
  refreshFocus();
}

/** Follows the focused tab, which also changes when another tabset is clicked or focused. */
export function refreshFocus() {
  const tab = handle ? focusedTab(handle) : undefined;
  const prev = useEditors.getState().focused;
  if (tab?.id !== prev?.tabId || (tab && href(tab.data.route) !== href(prev!.route))) {
    useEditors.setState({ focused: tab ? { tabId: tab.id, route: tab.data.route } : undefined });
  }
  syncUrl();
}

window.addEventListener("popstate", (e) => {
  const state = e.state as { i?: number } | null;
  navIndex = state?.i ?? 0;
  open(parse(location.pathname, location.search));
  useEditors.setState({ canBack: navIndex > 0, canForward: navIndex < navLength - 1 });
});
