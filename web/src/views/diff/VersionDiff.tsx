// Two versions of a resource side by side, picked from its pack history and its copies; by default the copy in use
// against the one beneath it. A tree compares as .sasm with only what the game reads, so a diff shows what changed
// in behaviour, with every byte or Sima a click away; any other resource compares as its text form.
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { History } from "../../api/History";
import type { OverrideStack } from "../../api/OverrideStack";
import { get } from "../../client";
import { entityKind } from "../../lib/entity";
import type { Syntax } from "../../lib/queries";
import { Segmented } from "../../ui/Segmented";
import { DiffTable } from "./DiffTable";
import { useSideText } from "./side";
import { defaultPair, versionsOf, type Version } from "./versions";
import styles from "./Diff.module.css";

export const SYNTAXES = [
  ["sasm", "Assembly"],
  ["sasm_exact", "Every byte"],
  ["sima", "Sima"],
] as const;

function VersionPicker({
  label,
  versions,
  value,
  onChange,
}: {
  label: string;
  versions: Version[];
  value: string | null;
  onChange: (hash: string) => void;
}) {
  return (
    <select className={styles.pick} aria-label={label} value={value ?? ""} onChange={(e) => onChange(e.target.value)}>
      {value === null && <option value="">None</option>}
      {versions.map((v) => (
        <option key={v.hash} value={v.hash}>
          {v.label}
          {v.inUse ? ", in use" : ""}
        </option>
      ))}
    </select>
  );
}

export function VersionDiff({ resourceKey, owner = null }: { resourceKey: string; owner?: string | null }) {
  const stack = useQuery({
    queryKey: ["overrides", resourceKey, false],
    queryFn: () => get<OverrideStack>("overrides", { key: resourceKey, fields: false }),
  });
  const history = useQuery({
    queryKey: ["history", resourceKey],
    queryFn: () => get<History>("history", { key: resourceKey, fields: true }),
  });
  const versions = useMemo(() => versionsOf(stack.data, history.data), [stack.data, history.data]);
  const [picked, setPicked] = useState<[string | null, string | null] | null>(null);
  const [left, right] = picked ?? defaultPair(stack.data, versions);
  const tree = entityKind(resourceKey) === "tree";
  const [syntax, setSyntax] = useState<Syntax>("sasm");
  const a = useSideText(left ? { key: resourceKey, copy: left } : null, syntax, owner);
  const b = useSideText(right ? { key: resourceKey, copy: right } : null, syntax, owner);

  const failed = stack.error ?? history.error;
  if (failed) return <p className={styles.error}>{failed.message}</p>;
  if (stack.isPending || history.isPending) return null;
  if (versions.length < 2) return <p className={styles.note}>Every copy is the same version.</p>;
  return (
    <section className={styles.diff} aria-label="Compare versions">
      <div className={styles.controls}>
        <VersionPicker label="Older version" versions={versions} value={left} onChange={(h) => setPicked([h, right])} />
        <span className={styles.dim}>against</span>
        <VersionPicker label="Newer version" versions={versions} value={right} onChange={(h) => setPicked([left, h])} />
        <span className={styles.grow} />
        {tree && <Segmented label="Syntax" options={SYNTAXES} value={syntax} onChange={setSyntax} />}
      </div>
      {(a.error ?? b.error) && <p className={styles.error}>{(a.error ?? b.error)!.message}</p>}
      {a.data && b.data && (
        <DiffTable
          left={a.data}
          right={b.data}
          tag={`${left}|${right}|${syntax}`}
          same={tree ? "No differences in this syntax." : undefined}
        />
      )}
    </section>
  );
}
