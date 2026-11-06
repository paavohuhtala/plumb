// The versions of a resource a diff can compare: each content hash once, named by the packs that ship it, then
// the copies in mods and other packages, named by where they live.
import type { History } from "../../../api/History";
import type { OverrideStack } from "../../../api/OverrideStack";
import { place } from "../../../lib/place";

export type Version = { hash: string; label: string; inUse: boolean };

const packRange = (packs: string[]) => (packs.length > 1 ? `${packs[0]} to ${packs.at(-1)}` : (packs[0] ?? ""));

/** Every distinct version, oldest pack first, the copies outside the packs' history after. */
export function versionsOf(stack: OverrideStack | undefined, history: History | undefined): Version[] {
  const used = stack?.copies[0]?.hash ?? null;
  const out = new Map<string, Version>();
  for (const f of history?.files ?? [])
    for (const v of f.versions)
      if (v.hash && !out.has(v.hash))
        out.set(v.hash, { hash: v.hash, label: packRange(v.packs), inUse: v.hash === used });
  for (const c of stack?.copies ?? [])
    if (c.hash && !out.has(c.hash)) out.set(c.hash, { hash: c.hash, label: place(c), inUse: c.hash === used });
  return [...out.values()];
}

/** The versions compared at first: the copy beneath the one in use against it, or else the version before it. */
export function defaultPair(stack: OverrideStack | undefined, versions: Version[]): [string | null, string | null] {
  const used = versions.find((v) => v.inUse)?.hash ?? versions.at(-1)?.hash ?? null;
  const beneath = stack?.copies.slice(1).find((c) => c.hash && c.hash !== used)?.hash;
  if (beneath) return [beneath, used];
  const at = versions.findIndex((v) => v.hash === used);
  return [at > 0 ? versions[at - 1].hash : null, used];
}
