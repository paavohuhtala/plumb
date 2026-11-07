import type { Changes } from "../../api/Changes";
import styles from "./Overrides.module.css";
import { Note } from "../../ui/Note";
import { ShowMore } from "../../ui/ShowMore";

/** The fields one copy changes in the copy beneath it. */
export function ChangeList({ changes }: { changes: Changes | null }) {
  if (!changes) return null;
  if (changes.kind === "none") return <Note className={styles.muted}>No fields to compare</Note>;
  return (
    <ul className={styles.changes}>
      {changes.fields.map((c) => (
        <li key={c.path}>
          <code>{c.path}</code> {c.old ?? "–"} → {c.new ?? "–"}
        </li>
      ))}
      {changes.more > 0 && (
        <li className={styles.muted}>
          <ShowMore inline count={changes.more} what="fields" />
        </li>
      )}
    </ul>
  );
}
