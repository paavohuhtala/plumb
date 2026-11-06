// A package's resources as the list narrows and counts them.
import type { Entry } from "../../api/Entry";

/** The resources whose name, type, group or instance contains `text`, ignoring case, of type `type` if one is picked. */
export function filterEntries(entries: Entry[], text: string, type: string): Entry[] {
  const q = text.trim().toLowerCase();
  return entries.filter(
    (e) =>
      (!type || e.type_name === type) &&
      (!q ||
        e.key.toLowerCase().includes(q) ||
        e.type_name.toLowerCase().includes(q) ||
        !!e.name?.toLowerCase().includes(q)),
  );
}

/** Types by how many of a package's resources they are, the commonest first. */
export function typeCounts(entries: Entry[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const e of entries) counts.set(e.type_name, (counts.get(e.type_name) ?? 0) + 1);
  return [...counts].toSorted((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}
