// Which queries an event from the daemon makes stale. Most of what the page shows is read from the indexes, so a
// change to either layer touches nearly all of it; what doesn't come from them, and an index update that read and
// removed nothing, leave what the page has alone.
import type { DaemonEvent } from "./events";

/** Queries about the game's executable and the page's own bundle: the indexes don't change them. */
const STATIC = new Set(["lua", "type-summaries", "languages", "docs"]);

/** Whether the query with this key is read from the indexes. */
const fromIndexes = (key: readonly unknown[]) => typeof key[0] === "string" && !STATIC.has(key[0]);

/**
 * The queries to mark stale for `event`: a test on a query's key, or null when nothing changed. `reconnected` is
 * for a hello after the first, when the daemon may have changed while the page was away.
 */
export function staleAfter(event: DaemonEvent, reconnected: boolean): ((key: readonly unknown[]) => boolean) | null {
  switch (event.type) {
    case "indexed":
      return event.read > 0 || event.removed > 0 ? fromIndexes : null;
    case "resync":
      return fromIndexes;
    case "hello":
      return reconnected ? fromIndexes : null;
    default:
      return null;
  }
}
