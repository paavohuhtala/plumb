// A key's override stack, as in mockup 02: the copy the game uses on top, solid with a check, and the copies it
// hides beneath it, dashed.
import { useQuery } from "@tanstack/react-query";
import { get } from "../../client";
import { place } from "../../lib/place";
import { navigate } from "../../route";
import { Icon } from "../../ui/Icon";
import type { LiveCopy } from "../../api/LiveCopy";
import type { OverrideStack } from "../../api/OverrideStack";
import { ChangeList } from "./ChangeList";
import styles from "./Overrides.module.css";

const hex = (n: number) => n.toString(16).toUpperCase().padStart(8, "0");

/** A copy, and the game's copy it sits over if it is user content, which a diff can compare it with. */
function Copy({
  resourceKey,
  copy,
  used,
  game,
}: {
  resourceKey: string;
  copy: LiveCopy;
  used: boolean;
  game?: LiveCopy;
}) {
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
      {game?.hash && copy.hash && game.hash !== copy.hash && (
        <button
          type="button"
          className={styles.compare}
          onClick={() => navigate({ view: "diff", a: `${resourceKey}@${game.hash}`, b: `${resourceKey}@${copy.hash}` })}
        >
          Compare with the game's
        </button>
      )}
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
      {stack.data?.copies.map((c, i, all) => (
        <Copy
          key={c.package + c.resource}
          resourceKey={resourceKey}
          copy={c}
          used={i === 0}
          game={c.layer === "user" ? all.slice(i + 1).find((g) => g.layer === "game") : undefined}
        />
      ))}
    </ol>
  );
}
