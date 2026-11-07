// Two resources compared in a tab of their own, such as a mod's copy against the game's, or an object against
// another with the same GUID. Each side is a key and, optionally, one copy of it by content hash.
import { useState } from "react";
import { entityKind } from "../../lib/keys";
import { place } from "../../lib/place";
import type { Syntax } from "../../api/Syntax";
import { navigate } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { DiffTable } from "./DiffTable";
import { parseSide, useSideText, type DiffSide } from "./side";
import { SYNTAXES } from "./VersionDiff";
import styles from "./Diff.module.css";
import { useOverrides } from "../../lib/queries";
import { Note } from "../../ui/Note";
import { KeyId } from "../../ui/TypeName";
import { BinaryDiff } from "./BinaryDiff";
import { LinkButton } from "../../ui/LinkButton";

/** A side's key, and where its copy lives. */
function SideName({ side }: { side: DiffSide }) {
  const stack = useOverrides(side.key);
  const copy = side.copy ? stack.data?.copies.find((c) => c.hash === side.copy) : stack.data?.copies[0];
  return (
    <div className={styles.sideName}>
      <LinkButton
        className={styles.link}
        onClick={() =>
          navigate({
            view: "resource",
            key: side.key,
            ...(side.copy && entityKind(side.key) === "tree" ? { copy: side.copy } : {}),
          })
        }
      >
        <KeyId id={side.key} />
      </LinkButton>
      <span className={styles.dim}>
        {copy ? place(copy) : ""}
        {!side.copy && ", in use"}
      </span>
    </div>
  );
}

export function DiffPage({ a, b }: { a: string; b: string }) {
  const left = parseSide(a);
  const right = parseSide(b);
  const tree = entityKind(left.key) === "tree" || entityKind(right.key) === "tree";
  const [syntax, setSyntax] = useState<Syntax>("sasm");
  const l = useSideText(left, syntax, null);
  const r = useSideText(right, syntax, null);
  // A side without a copy is the one in use, the first of its stack.
  const leftStack = useOverrides(left.key);
  const rightStack = useOverrides(right.key);
  const hashes = [left.copy ?? leftStack.data?.copies[0]?.hash, right.copy ?? rightStack.data?.copies[0]?.hash];
  // Equal text isn't equal content: where the copies' hashes differ, the bytes say how. A tree's text leaves out
  // what the game doesn't read, which its own message says.
  const bytes =
    !!l.data &&
    !!r.data &&
    (l.data.raw ||
      r.data.raw ||
      (!tree &&
        !!hashes[0] &&
        !!hashes[1] &&
        hashes[0] !== hashes[1] &&
        l.data.text.join("\n") === r.data.text.join("\n")));
  return (
    <div className={styles.view}>
      <LocationBar crumbs={[{ name: "Compare" }]}>
        {tree && <Segmented label="Syntax" options={SYNTAXES} value={syntax} onChange={setSyntax} />}
      </LocationBar>
      <div className={styles.scroller}>
        <div className={styles.page}>
          <div className={styles.sides}>
            <SideName side={left} />
            <SideName side={right} />
          </div>
          {(l.error ?? r.error) && (
            <Note kind="error" className={styles.note}>
              {(l.error ?? r.error)!.message}
            </Note>
          )}
          {bytes && <BinaryDiff left={left} right={right} />}
          {!bytes && l.data && r.data && (
            <DiffTable
              left={l.data}
              right={r.data}
              tag={`${a}|${b}|${syntax}`}
              same={tree ? "No differences in this syntax." : undefined}
            />
          )}
        </div>
      </div>
    </div>
  );
}
