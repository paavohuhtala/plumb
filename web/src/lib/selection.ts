// What is selected in a tree, per tab: its nodes and the name last clicked. A tree's views share them: a Sima line
// selects every node on it, and the assembly, the graph, the Problems list and the inspector show and change the
// same selection. Node indices are the same under every owner, so the selection stays when the owner changes.
import { useCallback } from "react";
import { create } from "zustand";
import { useEditors } from "./editors";
import { entityKind } from "./entity";
import { treeRef, type TreeRef } from "./tree";

const NONE: readonly number[] = [];

type Selection = { nodes: readonly number[]; target: string | null };

const useSelection = create<Record<string, Selection>>(() => ({}));

const slot = (tabId: string, key: string) => `${tabId} ${key}`;

// A closed tab's selections go with it.
useEditors.subscribe((s, prev) => {
  if (s.tabIds === prev.tabIds) return;
  const open = new Set(s.tabIds);
  const kept = Object.entries(useSelection.getState()).filter(([at]) => open.has(at.split(" ")[0]));
  if (kept.length < Object.keys(useSelection.getState()).length) useSelection.setState(Object.fromEntries(kept), true);
});

export function useSelectedNodes(tabId: string, key: string): readonly number[] {
  return useSelection((s) => s[slot(tabId, key)]?.nodes ?? NONE);
}

export function selectNodes(tabId: string, key: string, nodes: readonly number[]) {
  const at = slot(tabId, key);
  useSelection.setState((s) => ({ [at]: { target: s[at]?.target ?? null, nodes } }));
}

/** The target of the name last clicked, highlighted wherever it occurs. */
export function useSelectedTarget(tabId: string, key: string): string | null {
  return useSelection((s) => s[slot(tabId, key)]?.target ?? null);
}

export function selectTarget(tabId: string, key: string, target: string | null) {
  const at = slot(tabId, key);
  useSelection.setState((s) => ({ [at]: { nodes: s[at]?.nodes ?? NONE, target } }));
}

// Nodes to select in a tree when a tab shows it, such as the call site a reference points at; the page showing
// the tree, already open or opened by it, takes them.
const usePending = create<Record<string, readonly number[] | undefined>>(() => ({}));
export const pendingKey = (key: string) =>
  key
    .replace(/^plumb:tree\//, "plumb:BHAV/")
    .split("?")[0]
    .toUpperCase();

export function selectOnOpen(key: string, nodes: readonly number[]) {
  usePending.setState({ [pendingKey(key)]: nodes });
}

/** The nodes waiting for `key`, and a function that marks them taken. */
export function usePendingNodes(key: string): [readonly number[] | undefined, () => void] {
  const at = pendingKey(key);
  const taken = useCallback(() => usePending.setState({ [at]: undefined }), [at]);
  return [usePending((s) => s[at]), taken];
}

/** The tree the focused tab shows, with the tab. */
export function useFocusedTree(): (TreeRef & { tabId: string }) | undefined {
  const focused = useEditors((s) => s.focused);
  if (focused?.route.view !== "resource" || entityKind(focused.route.key) !== "tree") return undefined;
  return { tabId: focused.tabId, ...treeRef(focused.route.key) };
}
