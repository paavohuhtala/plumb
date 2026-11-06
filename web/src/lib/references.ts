// What the References panel shows: the references to and from one resource, picked with X in a code view or from
// the inspector. A name's target becomes the resource it names; places in a tree, fields and primitives have none.
import { create } from "zustand";
import { useLayout } from "./layout";

export const useReferenceTarget = create<{ key: string | null }>(() => ({ key: null }));

/** Shows the references of `key` in the bottom panel. */
export function showReferences(key: string) {
  useReferenceTarget.setState({ key });
  useLayout.getState().setBottomTab("references");
}
