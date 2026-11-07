// Two versions of a resource side by side, picked from its pack history and its copies; by default the copy in use
// against the one beneath it. A tree compares as .sasm with only what the game reads, so a diff shows what changed
// in behaviour, with every byte or Sima a click away, and the older version opens as code of its own; any other
// resource compares as its text form.
import { useMemo, useState } from "react";
import { entityKind } from "../../lib/keys";
import type { Syntax } from "../../api/Syntax";
import { Segmented } from "../../ui/Segmented";
import { BinaryDiff } from "./BinaryDiff";
import { DiffTable } from "./DiffTable";
import { useSideText } from "./side";
import { defaultPair, versionsOf, type Version } from "./versions";
import styles from "./Diff.module.css";
import { useHistory, useOverrides } from "../../lib/queries";
import { Note } from "../../ui/Note";
import { Select } from "../../ui/Select";
import { LinkButton } from "../../ui/LinkButton";
import { navigate } from "../../route";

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
    <Select className={styles.pick} aria-label={label} value={value ?? ""} onChange={(e) => onChange(e.target.value)}>
      {value === null && <option value="">None</option>}
      {versions.map((v) => (
        <option key={v.hash} value={v.hash}>
          {v.label}
          {v.inUse ? ", in use" : ""}
        </option>
      ))}
    </Select>
  );
}

export function VersionDiff({ resourceKey, owner = null }: { resourceKey: string; owner?: string | null }) {
  const stack = useOverrides(resourceKey);
  const history = useHistory(resourceKey);
  const versions = useMemo(() => versionsOf(stack.data, history.data), [stack.data, history.data]);
  const [picked, setPicked] = useState<[string | null, string | null] | null>(null);
  const [left, right] = picked ?? defaultPair(stack.data, versions);
  const tree = entityKind(resourceKey) === "tree";
  const [syntax, setSyntax] = useState<Syntax>("sasm");
  const a = useSideText(left ? { key: resourceKey, copy: left } : null, syntax, owner);
  const b = useSideText(right ? { key: resourceKey, copy: right } : null, syntax, owner);

  // The two versions differ in content by definition: where their text doesn't show it, or there is none, the bytes do.
  const bytes =
    !!a.data && !!b.data && (a.data.raw || b.data.raw || (!tree && a.data.text.join("\n") === b.data.text.join("\n")));

  const failed = stack.error ?? history.error;
  if (failed)
    return (
      <Note kind="error" className={styles.note}>
        {failed.message}
      </Note>
    );
  if (stack.isPending || history.isPending) return null;
  if (versions.length < 2) return <Note className={styles.note}>Every copy is the same version.</Note>;
  return (
    <section className={styles.diff} aria-label="Compare versions">
      <div className={styles.controls}>
        <VersionPicker label="Older version" versions={versions} value={left} onChange={(h) => setPicked([h, right])} />
        {tree && left && !versions.find((v) => v.hash === left)?.inUse && (
          <LinkButton
            aria-label="Open the older version"
            onClick={() => navigate({ view: "resource", key: resourceKey, copy: left })}
          >
            Open
          </LinkButton>
        )}
        <span className={styles.dim}>against</span>
        <VersionPicker label="Newer version" versions={versions} value={right} onChange={(h) => setPicked([left, h])} />
        <span className={styles.grow} />
        {tree && <Segmented label="Syntax" options={SYNTAXES} value={syntax} onChange={setSyntax} />}
      </div>
      {(a.error ?? b.error) && (
        <Note kind="error" className={styles.note}>
          {(a.error ?? b.error)!.message}
        </Note>
      )}
      {bytes && left && right && (
        <BinaryDiff left={{ key: resourceKey, copy: left }} right={{ key: resourceKey, copy: right }} />
      )}
      {!bytes && a.data && b.data && (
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
