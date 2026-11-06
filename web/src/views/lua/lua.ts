// How the Lua API reads: signatures in Lua's own call syntax, owners by name, and the filter over them.
import type { LuaOwnerKind } from "../../api/LuaOwnerKind";
import type { LuaFunction } from "../../api/LuaFunction";
import type { LuaOwner } from "../../api/LuaOwner";

/** The anchor of an owner in the page and its route: `globals`, or its name. */
export const ownerAnchor = (owner: LuaOwner) => owner.name || "globals";

export const ownerTitle = (owner: LuaOwner) => owner.name || "Globals";

const KIND: Record<LuaOwnerKind, string> = { global: "Global functions", namespace: "Namespace", class: "Class" };
export const ownerKind = (owner: LuaOwner) => KIND[owner.kind];

/** How a function is called: `name`, `Namespace.name` or `Class:name`. */
export function callName(owner: LuaOwner, fn: Pick<LuaFunction, "name" | "call">): string {
  if (!owner.name) return fn.name;
  return `${owner.name}${fn.call === "method" ? ":" : "."}${fn.name}`;
}

/** A function's parameters, `...` where the analysis couldn't recover them, and `any` for one it skipped. */
export function paramList(fn: LuaFunction): string {
  if (!fn.params.length) return "...";
  const last = Math.max(...fn.params.map((p) => p.index));
  const params = Array.from({ length: last }, (_, i) => {
    const types = fn.params.find((p) => p.index === i + 1)?.types ?? [];
    return `p${i + 1}: ${types.join(" | ") || "any"}`;
  });
  return [...params, ...(fn.variadic ? ["..."] : [])].join(", ");
}

/** What a function returns: its types, `any` for each result of unknown type, or nothing. */
export function resultList(fn: LuaFunction): string {
  if (fn.result_types.length) return fn.result_types.join(", ");
  return Array.from({ length: fn.results }, () => "any").join(", ");
}

/** `Owner.name(p1: integer, ...) -> boolean`. */
export function signature(owner: LuaOwner, fn: LuaFunction): string {
  const results = resultList(fn);
  return `${callName(owner, fn)}(${paramList(fn)})${results ? ` -> ${results}` : ""}`;
}

/** An effect class as words: `world_read` reads "world read". */
export const effectName = (effect: string) => effect.replace(/_/g, " ");

/** The owners with the functions whose name, call or effect contains `text`, ignoring case; an owner whose name
 *  matches keeps all its functions. */
export function filterOwners(owners: LuaOwner[], text: string): LuaOwner[] {
  const q = text.trim().toLowerCase();
  if (!q) return owners;
  return owners.flatMap((o) => {
    if (o.name.toLowerCase().includes(q)) return [o];
    const functions = o.functions.filter(
      (f) => callName(o, f).toLowerCase().includes(q) || effectName(f.effect).includes(q),
    );
    const constants = o.constants.filter((c) => c.name.toLowerCase().includes(q));
    return functions.length || constants.length ? [{ ...o, functions, constants }] : [];
  });
}
