// The inspector beside a resource page: its key, its size and text form, and the copy the game uses.
import { useQuery } from "@tanstack/react-query";
import type { OverrideStack } from "../../api/OverrideStack";
import { get } from "../../client";
import { place } from "../../lib/place";
import { useRead } from "../../lib/queries";
import { parseKey } from "../../lib/keys";
import styles from "../../ui/Inspector.module.css";
import { num } from "../../lib/format";

const FORMS: Record<string, string> = { sasm: ".sasm", toml: "TOML", group: "TOML (group)", raw: "None" };

export function ResourceInspector({ resourceKey }: { resourceKey: string }) {
  const read = useRead(resourceKey);
  const stack = useQuery({
    queryKey: ["overrides", resourceKey, false],
    queryFn: () => get<OverrideStack>("overrides", { key: resourceKey, fields: false }),
  });
  const { type, group, instance } = parseKey(resourceKey);
  const id = `${group}/${instance}`;
  const used = stack.data?.copies[0];
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{type}</h3>
        <div className={styles.sub}>{id}</div>
      </div>
      <dl className={styles.props}>
        {read.data && (
          <>
            <dt>Size</dt>
            <dd>{num(read.data.size)} bytes</dd>
            <dt>Text form</dt>
            <dd>{FORMS[read.data.form] ?? read.data.form}</dd>
          </>
        )}
        {used && (
          <>
            <dt>In use</dt>
            <dd>{place(used)}</dd>
          </>
        )}
        {stack.data && stack.data.copies.length > 1 && (
          <>
            <dt>Copies</dt>
            <dd>{stack.data.copies.length}</dd>
          </>
        )}
        {read.data?.path && (
          <>
            <dt>Source path</dt>
            <dd className={styles.code}>{read.data.path}</dd>
          </>
        )}
      </dl>
    </div>
  );
}
