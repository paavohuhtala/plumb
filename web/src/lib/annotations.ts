// Annotations: comments on a tree's nodes and names and types for its variables, kept in annotation files the
// daemon edits. An edit is one operation, `annotate(address, field, value)`; an empty value removes the entry.
// After each edit the daemon sends `annotated`, and every source of that tree is fetched again. A source carries
// the annotations of its tree; a stale file's are listed for review but not applied to the text.
import { useMutation, type QueryClient } from "@tanstack/react-query";
import type { Annotate } from "../api/Annotate";
import type { Annotated } from "../api/Annotated";
import type { Source } from "../api/Source";
import type { VariableAnnotation } from "../api/VariableAnnotation";
import { create } from "zustand";
import { post } from "../client";
import { useLayout } from "./layout";

/** A tree key in its entity form, `plumb:tree/<group>/<instance>`, upper case, without an owner. */
export function treeAddress(key: string): string {
  const [g, i] = key
    .replace(/^plumb:/, "")
    .split("?")[0]
    .split("#")[0]
    .split("/")
    .slice(1);
  return `plumb:tree/${g?.toUpperCase()}/${i?.toUpperCase()}`;
}

/** The address of a node, for its comment. */
export const nodeAddress = (key: string, node: number) => `${treeAddress(key)}#n${node}`;

/** Whether a target names a variable that can be renamed and retyped here: a local or temp slot with its web.
 *  Parameters are named in the library's declarations instead. */
export const isVariable = (target: string) => /#(local|temp)\[\d+\]@(n\d+|entry)$/.test(target);

/** A variable's slot as the code shows it before it has a name, such as `local[0]`. */
export const slotOf = (address: string) => /#((local|temp)\[\d+\])@/.exec(address)?.[1] ?? address;

/** A request to edit a node's comment in the inspector, from a view without an inline editor, such as the graph. */
export const useCommentRequest = create<{ node: number | null; at: number }>(() => ({ node: null, at: 0 }));

export function requestComment(node: number) {
  useLayout.getState().setOpen("right", true);
  useCommentRequest.setState({ node, at: Date.now() });
}

const annotate = (edit: Annotate): Promise<Annotated> =>
  post<Annotated>("annotate", { ...edit, value: edit.value?.trim() ? edit.value.trim() : null });

/** Saves an annotation edit. The `annotated` event that follows fetches the tree's sources again. */
export const useAnnotate = () => useMutation({ mutationFn: annotate });

/** Fetches every source of `tree` again, in every owner and syntax. */
export function refetchSources(client: QueryClient, tree: string) {
  const address = treeAddress(tree);
  return client.invalidateQueries({
    predicate: (q) => q.queryKey[0] === "source" && treeAddress(String(q.queryKey[1])) === address,
  });
}

/** The comments on a source's nodes, by node. */
export const commentsOf = (source: Source): Map<number, string> =>
  new Map(source.annotations?.comments.map((c) => [c.node, c.text]) ?? []);

/** The stored name and type of a variable, by its address. */
export const variablesOf = (source: Source): Map<string, VariableAnnotation> =>
  new Map(source.annotations?.variables.map((v) => [v.address, v]) ?? []);

/** A variable's annotation as a hover shows it: its type. Its name is in the code. */
export const describeVariable = (v: VariableAnnotation | undefined): string | undefined => v?.type ?? undefined;
