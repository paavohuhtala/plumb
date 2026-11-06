// What the References panel shows: the references to and from one resource, picked with X in a code view or from
// the inspector. A name's target becomes the resource it names; places in a tree, fields and primitives have none.
import { create } from "zustand";
import { useLayout } from "./layout";

/** The resource key a token's target refers to, for its references. */
export function referenceKey(target: string): string | null {
  const hash = target.lastIndexOf("#");
  const fragment = hash > target.lastIndexOf("/");
  if (target.startsWith("plumb:tree/"))
    return fragment ? null : target.replace("plumb:tree/", "plumb:BHAV/").split("?")[0];
  if (/^plumb:(field|primitive|lua|object)\//.test(target)) return null;
  return fragment ? target.slice(0, hash) : target;
}

export const useReferenceTarget = create<{ key: string | null }>(() => ({ key: null }));

/** Shows the references of `key` in the bottom panel. */
export function showReferences(key: string) {
  useReferenceTarget.setState({ key });
  useLayout.getState().setBottomTab("references");
}
