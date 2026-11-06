// Two resources compared in a tab of their own, such as a mod's copy against the game's, or an object against
// another with the same GUID. Each side is a key and, optionally, one copy of it by content hash.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { OverrideStack } from "../../api/OverrideStack";
import { get } from "../../client";
import { entityKind } from "../../lib/keys";
import { place } from "../../lib/place";
import type { Syntax } from "../../lib/queries";
import { navigate } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { DiffTable } from "./DiffTable";
import { parseSide, useSideText, type DiffSide } from "./side";
import { SYNTAXES } from "./VersionDiff";
import styles from "./Diff.module.css";
import { bareKey } from "../../lib/keys";

/** A side's key, and where its copy lives. */
function SideName({ side }: { side: DiffSide }) {
  const stack = useQuery({
    queryKey: ["overrides", side.key, false],
    queryFn: () => get<OverrideStack>("overrides", { key: side.key, fields: false }),
  });
  const copy = side.copy ? stack.data?.copies.find((c) => c.hash === side.copy) : stack.data?.copies[0];
  return (
    <div className={styles.sideName}>
      <button type="button" className={styles.link} onClick={() => navigate({ view: "resource", key: side.key })}>
        {bareKey(side.key)}
      </button>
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
          {(l.error ?? r.error) && <p className={styles.error}>{(l.error ?? r.error)!.message}</p>}
          {l.data && r.data && (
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
