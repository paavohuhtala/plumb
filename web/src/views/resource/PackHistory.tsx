// A resource's history across the packs: each run of packs that ship the same contents, and the fields that changed
// from the run before.
import { Label } from "../../ui/Label";
import { ChangeList } from "../overrides/ChangeList";
import styles from "./ResourcePage.module.css";
import { useHistory } from "../../lib/queries";
import { Note } from "../../ui/Note";

const packRange = (packs: string[]) => (packs.length > 1 ? `${packs[0]} to ${packs.at(-1)}` : packs[0]);

export function PackHistory({ resourceKey }: { resourceKey: string }) {
  const history = useHistory(resourceKey);
  if (history.error) return <Note kind="error">{history.error.message}</Note>;
  if (!history.data?.files.length) return null;
  return (
    <section className={styles.sect} aria-label="History">
      <Label as="h3">History</Label>
      {history.data.files.map((f) => (
        <div key={f.rel + f.resource} className={styles.file}>
          <div className={styles.dim}>{f.rel}</div>
          <ol className={styles.versions}>
            {f.versions.map((v) => (
              <li key={v.packs[0]}>
                <span>{packRange(v.packs)}</span>
                {!v.hash && <span className={styles.dim}>absent</span>}
                <ChangeList changes={v.changes} />
              </li>
            ))}
          </ol>
        </div>
      ))}
    </section>
  );
}
