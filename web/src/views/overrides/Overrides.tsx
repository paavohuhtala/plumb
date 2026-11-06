// A key's override stack, as in mockup 02: the copy the game uses on top, solid with a check, and the copies it
// hides beneath it, dashed.
import { place } from "../../lib/place";
import { navigate } from "../../route";
import { Icon } from "../../ui/Icon";
import type { LiveCopy } from "../../api/LiveCopy";
import { ChangeList } from "./ChangeList";
import styles from "./Overrides.module.css";
import { hexDigits } from "../../lib/format";
import { useOverrides } from "../../lib/queries";
import { compareRoute } from "../diff/side";
import { Note } from "../../ui/Note";
import { LinkButton } from "../../ui/LinkButton";
import { entityKind } from "../../lib/keys";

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
  const compare = compareRoute(resourceKey, game?.hash, copy.hash);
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
        {copy.resource !== 0 && <span className={styles.word}> {hexDigits(copy.resource)}</span>}
      </button>
      <span className={styles.place}>
        {place(copy)}
        {copy.same_as_beneath && ", same as the copy beneath"}
      </span>
      {!used && copy.hash && entityKind(resourceKey) === "tree" && (
        <LinkButton
          className={styles.open}
          onClick={() => navigate({ view: "resource", key: resourceKey, copy: copy.hash! })}
        >
          Open this copy
        </LinkButton>
      )}
      {compare && game?.hash !== copy.hash && (
        <button type="button" className={styles.compare} onClick={() => navigate(compare)}>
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
  const stack = useOverrides(resourceKey, fields);
  if (stack.error) return <Note kind="error">{stack.error.message}</Note>;
  if (stack.data?.copies.length === 0) return <Note className={styles.muted}>No loaded copy</Note>;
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
