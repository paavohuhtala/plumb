// A key's override stack, as in mockup 02: the copy the game uses on top, solid with a check, and the copies it
// hides beneath it, dashed.
import { useQuery } from "@tanstack/react-query";
import { get } from "../../client";
import { navigate } from "../../route";
import { Icon } from "../../ui/Icon";
import type { LiveCopy } from "../../api/LiveCopy";
import type { OverrideStack } from "../../api/OverrideStack";
import { ChangeList } from "./ChangeList";
import styles from "./Overrides.module.css";

const hex = (n: number) => n.toString(16).toUpperCase().padStart(8, "0");

/** Where a copy lives: its pack and folder in the game, or its folder in the user's Downloads. */
function place(c: LiveCopy): string {
  const folder = c.rel.split("/").slice(0, -1).join("/");
  if (c.layer === "game") return folder ? `${c.pack}, ${folder}` : c.pack;
  return folder || "Downloads";
}

function Copy({ copy, used }: { copy: LiveCopy; used: boolean }) {
  const file = copy.rel.split("/").pop() ?? copy.rel;
  return (
    <li className={styles.copy} data-used={used || undefined}>
      <Icon name={used ? "check" : "shadow"} label={used ? "In use" : "Hidden"} />
      <button
        type="button"
        className={styles.file}
        title={copy.package}
        onClick={() => navigate({ view: "package", path: copy.package })}
      >
        {file}
        {copy.resource !== 0 && <span className={styles.word}> {hex(copy.resource)}</span>}
      </button>
      <span className={styles.place}>
        {place(copy)}
        {copy.same_as_beneath && ", same as the copy beneath"}
      </span>
      {copy.changes && (
        <div className={styles.detail}>
          <ChangeList changes={copy.changes} />
        </div>
      )}
    </li>
  );
}

export function Overrides({ resourceKey, fields }: { resourceKey: string; fields: boolean }) {
  const stack = useQuery({
    queryKey: ["overrides", resourceKey, fields],
    queryFn: () => get<OverrideStack>("overrides", { key: resourceKey, fields }),
  });
  if (stack.error) return <p className={styles.error}>{stack.error.message}</p>;
  if (stack.data?.copies.length === 0) return <p className={styles.muted}>No loaded copy</p>;
  return (
    <ol className={styles.stack} aria-label="Copies, the one in use first">
      {stack.data?.copies.map((c, i) => (
        <Copy key={c.package + c.resource} copy={c} used={i === 0} />
      ))}
    </ol>
  );
}
