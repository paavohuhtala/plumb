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
import { href, isRoute, parse, setOpener, type OpenOptions, type Route } from "../route";
import { canBack, canForward, movedTo, planOpen, pushed, type Nav, type TabData } from "./tabs";
import type { Entry } from "../api/Entry";
import type { Interaction } from "../api/Interaction";
import type { LuaFunction } from "../api/LuaFunction";
import type { LuaOwner } from "../api/LuaOwner";
import type { Object as GameObject } from "../api/Object";
import type { ObjectSummary } from "../api/ObjectSummary";
import type { PatternSummary } from "../api/PatternSummary";

export type { TabData };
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
  | { kind: "pattern"; pattern: PatternSummary }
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
// Position in the browser's history among this session's entries, the index kept in `history.state`.
let nav: Nav = { index: 0, length: 1 };

const newTabId = () => `tab-${Date.now().toString(36)}-${serial++}`;

function tabsets(node: WorkspaceNode<TabData>): TabsetNode<TabData>[] {
  return node.type === "tabset" ? [node] : node.children.flatMap(tabsets);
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
    nav = pushed(nav);
    history.pushState({ i: nav.index }, "", target);
  }
  useEditors.setState({ canBack: canBack(nav), canForward: canForward(nav) });
}

function open(route: Route, options: OpenOptions = {}) {
  const h = handle;
  if (!h) {
    pending = { route, options };
    return;
  }
  const plan = planOpen(tabsets(h.getModel().root), h.getActiveTabsetId(), route, options, newTabId);
  if (plan?.kind === "select") {
    if (plan.data) h.updateTab(plan.tabId, { data: plan.data });
    h.selectTab(plan.tabId);
  } else if (plan?.kind === "add") {
    h.addTab(plan.tab, { tabsetId: plan.tabsetId });
    if (plan.split) h.moveTab(plan.tab.id, { region: "right", tabsetId: plan.tabsetId });
    if (plan.focus) focusRequest = plan.tab.id;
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
  if (canBack(nav)) history.back();
}

export function goForward() {
  if (canForward(nav)) history.forward();
}

/** Connects the Workspace once it mounts; called with null when it unmounts. */
export function attachWorkspace(h: Handle | null) {
  handle = h;
  if (!h) return;
  const start = history.state as { i?: number } | null;
  nav = { index: start?.i ?? 0, length: (start?.i ?? 0) + 1 };
  history.replaceState({ i: nav.index }, "", location.pathname + location.search + location.hash);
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
  nav = movedTo(nav, state?.i ?? 0);
  open(parse(location.pathname, location.search));
  useEditors.setState({ canBack: canBack(nav), canForward: canForward(nav) });
});
