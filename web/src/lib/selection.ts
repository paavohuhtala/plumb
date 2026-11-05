// The nodes selected in a tree, per tab. A tree's views share them: a Sima line selects every node on it, and the
// assembly, the graph and the Problems list show and change the same selection. Node indices are the same under
// every owner, so the selection stays when the owner changes.
import { create } from "zustand";
import { useEditors } from "./editors";
import { entityKind } from "./entity";
import { treeRef, type TreeRef } from "./tree";

const NONE: readonly number[] = [];

const useSelection = create<Record<string, readonly number[]>>(() => ({}));

const slot = (tabId: string, key: string) => `${tabId} ${key}`;

export function useSelectedNodes(tabId: string, key: string): readonly number[] {
  return useSelection((s) => s[slot(tabId, key)] ?? NONE);
}

export function selectNodes(tabId: string, key: string, nodes: readonly number[]) {
  useSelection.setState({ [slot(tabId, key)]: nodes });
}

/** The tree the focused tab shows, with the tab. */
export function useFocusedTree(): (TreeRef & { tabId: string }) | undefined {
  const focused = useEditors((s) => s.focused);
  if (focused?.route.view !== "resource" || entityKind(focused.route.key) !== "tree") return undefined;
  return { tabId: focused.tabId, ...treeRef(focused.route.key) };
}
