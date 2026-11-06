// A resource's history across the packs: each run of packs that ship the same contents, and the fields that changed
// from the run before.
import { useQuery } from "@tanstack/react-query";
import type { History } from "../../api/History";
import { get } from "../../client";
import { Label } from "../../ui/Label";
import { ChangeList } from "../overrides/ChangeList";
import styles from "./ResourcePage.module.css";

const packRange = (packs: string[]) => (packs.length > 1 ? `${packs[0]} to ${packs.at(-1)}` : packs[0]);

export function PackHistory({ resourceKey }: { resourceKey: string }) {
  const history = useQuery({
    queryKey: ["history", resourceKey],
    queryFn: () => get<History>("history", { key: resourceKey, fields: true }),
  });
  if (history.error) return <p className={styles.error}>{history.error.message}</p>;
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
