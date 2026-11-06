// The rules of the editor's tabs, apart from the Workspace that shows them: where a route opens, and how back and
// forward move through this session's history. editors.ts carries the plans out.
import { href, sameTab, type OpenOptions, type Route } from "../route";

/** A tab shows a route. The preview tab is replaced by the next route opened; any other tab stays. */
export type TabData = { route: Route; preview: boolean };

/** What planning needs of a tabset: its id and its tabs, in order. */
export type TabsetView = { id: string; tabs: readonly { id: string; data: TabData }[] };

/** What opening a route does to the tabs. */
export type OpenPlan =
  /** A new tab in a tabset; `split` puts it in a new group to the right of that tabset. */
  | { kind: "add"; tab: { id: string; data: TabData }; tabsetId: string; split: boolean; focus: boolean }
  /** An existing tab is selected, showing `data` first if it is given. */
  | { kind: "select"; tabId: string; data?: TabData };

/** Where `route` opens among `tabsets`, from the active one: beside it, in the tab that shows the same thing, in
 *  the preview tab, or in a new tab. `newId` names a tab it adds. */
export function planOpen(
  tabsets: readonly TabsetView[],
  activeId: string | null | undefined,
  route: Route,
  options: OpenOptions,
  newId: () => string,
): OpenPlan | null {
  const tabset = tabsets.find((s) => s.id === activeId) ?? tabsets[0];
  if (!tabset) return null;
  if (options.side) {
    const tab = { id: newId(), data: { route, preview: false } };
    const beside = tabsets[tabsets.indexOf(tabset) + 1] ?? tabsets.find((s) => s !== tabset);
    return beside
      ? { kind: "add", tab, tabsetId: beside.id, split: false, focus: true }
      : { kind: "add", tab, tabsetId: tabset.id, split: true, focus: true };
  }
  // A tab showing the same thing, perhaps another view of it, switches to the route.
  const existing = options.newTab ? undefined : tabset.tabs.find((t) => sameTab(t.data.route, route));
  if (existing)
    return href(existing.data.route) === href(route)
      ? { kind: "select", tabId: existing.id }
      : { kind: "select", tabId: existing.id, data: { ...existing.data, route } };
  const preview = options.newTab ? undefined : tabset.tabs.find((t) => t.data.preview);
  if (preview) return { kind: "select", tabId: preview.id, data: { route, preview: true } };
  return {
    kind: "add",
    tab: { id: newId(), data: { route, preview: !options.newTab } },
    tabsetId: tabset.id,
    split: false,
    focus: false,
  };
}

/** Where the session stands in the browser's history: the entry it is at, and how many it has made. */
export type Nav = { index: number; length: number };

/** A new entry after the current one; entries forward of it are gone. */
export const pushed = (nav: Nav): Nav => ({ index: nav.index + 1, length: nav.index + 2 });

/** At entry `index` after back or forward, which keeps the entries. */
export const movedTo = (nav: Nav, index: number): Nav => ({ index, length: Math.max(nav.length, index + 1) });

export const canBack = (nav: Nav) => nav.index > 0;
export const canForward = (nav: Nav) => nav.index < nav.length - 1;
