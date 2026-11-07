// The inspector for a resource picked in a package: its key, sizes and hash, and the copies of it the game loads.
import type { Entry } from "../../api/Entry";
import { navigate } from "../../route";
import { Overrides } from "../overrides/Overrides";
import styles from "../../ui/Inspector.module.css";
import { num } from "../../lib/format";
import { LinkButton } from "../../ui/LinkButton";
import { KeyId, TypeName } from "../../ui/TypeName";

export function EntryInspector({ entry }: { entry: Entry }) {
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{entry.name ?? <TypeName name={entry.type_name} />}</h3>
        <div className={styles.sub}>
          {entry.name ? (
            <>
              <TypeName name={entry.type_name} />, resource
            </>
          ) : (
            "Resource"
          )}{" "}
          {entry.idx} of the package
        </div>
      </div>
      <dl className={styles.props}>
        <dt>Key</dt>
        <dd className={styles.code}>
          <LinkButton onClick={() => navigate({ view: "resource", key: entry.key })}>
            <KeyId id={entry.key} />
          </LinkButton>
        </dd>
        <dt>Size</dt>
        <dd>
          {entry.size === null ? "Unreadable" : `${num(entry.size)} bytes`}
          {entry.stored !== entry.size && `, ${num(entry.stored)} stored`}
        </dd>
        {entry.hash && (
          <>
            <dt>Hash</dt>
            <dd className={styles.code}>{entry.hash}</dd>
          </>
        )}
      </dl>
      <Overrides resourceKey={entry.key} fields={false} />
    </div>
  );
}
