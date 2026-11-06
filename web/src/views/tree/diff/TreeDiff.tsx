// Two versions of a tree side by side: by default the copy in use against the one beneath it, in .sasm with only
// what the game reads, so a diff shows what changed in behaviour. Every byte or Sima are a click away. Unchanged
// runs fold; a click on a line marks its nodes on that side.
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { History } from "../../../api/History";
import type { OverrideStack } from "../../../api/OverrideStack";
import type { Source } from "../../../api/Source";
import { get } from "../../../client";
import { useSource, type Syntax } from "../../../lib/queries";
import { Segmented } from "../../../ui/Segmented";
import { codeLines, lineNodes, type Segment } from "../code";
import { KIND } from "../CodeView";
import { diffLines, hunks, type DiffRow } from "./lineDiff";
import { defaultPair, versionsOf, type Version } from "./versions";
import styles from "./TreeDiff.module.css";

const SYNTAXES = [
  ["sasm", "Assembly"],
  ["sasm_exact", "Every byte"],
  ["sima", "Sima"],
] as const;

type Side = "left" | "right";

/** A side's text as lines of tokens, and the nodes on each line. */
function useSide(source: Source | undefined) {
  return useMemo(
    () => ({
      lines: source ? codeLines(source.text, source.tokens) : [],
      text: source ? source.text.replace(/\n$/, "").split("\n") : [],
      nodes: source ? lineNodes(source.map) : new Map<number, number[]>(),
    }),
    [source],
  );
}

function Code({ segs }: { segs: Segment[] | undefined }) {
  return (
    <>
      {segs?.map((s, i) => {
        const kind = s.kind ? KIND[s.kind] : undefined;
        // A run is where it starts in its line.
        const at = segs.slice(0, i).reduce((n, x) => n + x.text.length, 0);
        return kind ? (
          <span key={at} className={kind}>
            {s.text}
          </span>
        ) : (
          s.text
        );
      })}
    </>
  );
}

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

export function TreeDiff({ treeKey, owner }: { treeKey: string; owner: string | null }) {
  const stack = useQuery({
    queryKey: ["overrides", treeKey, false],
    queryFn: () => get<OverrideStack>("overrides", { key: treeKey, fields: false }),
  });
  const history = useQuery({
    queryKey: ["history", treeKey],
    queryFn: () => get<History>("history", { key: treeKey, fields: true }),
  });
  const versions = useMemo(() => versionsOf(stack.data, history.data), [stack.data, history.data]);
  const [picked, setPicked] = useState<[string | null, string | null] | null>(null);
  const [left, right] = picked ?? defaultPair(stack.data, versions);
  const [syntax, setSyntax] = useState<Syntax>("sasm");
  const a = useSource(treeKey, syntax, owner, !!left, left);
  const b = useSource(treeKey, syntax, owner, !!right, right);
  const sa = useSide(a.data);
  const sb = useSide(b.data);
  const rows = useMemo(() => diffLines(sa.text, sb.text), [sa.text, sb.text]);
  const [open, setOpen] = useState(new Set<string>());
  const [mark, setMark] = useState<{ side: Side; nodes: number[] } | null>(null);

  const failed = stack.error ?? history.error;
  if (failed) return <p className={styles.error}>{failed.message}</p>;
  if (stack.isPending || history.isPending) return null;
  if (versions.length < 2) return <p className={styles.note}>Every copy is the same version.</p>;

  const marked = (side: Side, line: number | null) => {
    if (!mark || mark.side !== side || line === null) return false;
    return (side === "left" ? sa : sb).nodes.get(line)?.some((n) => mark.nodes.includes(n)) ?? false;
  };
  const pick = (side: Side, line: number | null) => {
    const nodes = line === null ? undefined : (side === "left" ? sa : sb).nodes.get(line);
    setMark(nodes ? { side, nodes } : null);
  };
  const row = (r: DiffRow) => (
    <div key={`${r.left}:${r.right}`} className={styles.row} data-kind={r.kind}>
      <span className={styles.num}>{r.left === null ? "" : r.left + 1}</span>
      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events */}
      <span
        className={styles.text}
        data-side="left"
        data-marked={marked("left", r.left) || undefined}
        onClick={() => pick("left", r.left)}
      >
        {r.left !== null && <Code segs={sa.lines[r.left]} />}
      </span>
      <span className={styles.num}>{r.right === null ? "" : r.right + 1}</span>
      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events */}
      <span
        className={styles.text}
        data-side="right"
        data-marked={marked("right", r.right) || undefined}
        onClick={() => pick("right", r.right)}
      >
        {r.right !== null && <Code segs={sb.lines[r.right]} />}
      </span>
    </div>
  );

  const ready = a.data && b.data;
  const changed = rows.some((r) => r.kind !== "same");
  // Unfolded runs belong to the versions and syntax they were unfolded in.
  const tag = `${left}|${right}|${syntax}`;
  return (
    <section className={styles.diff} aria-label="Compare versions">
      <div className={styles.controls}>
        <VersionPicker label="Older version" versions={versions} value={left} onChange={(h) => setPicked([h, right])} />
        <span className={styles.dim}>against</span>
        <VersionPicker label="Newer version" versions={versions} value={right} onChange={(h) => setPicked([left, h])} />
        <span className={styles.grow} />
        <Segmented label="Syntax" options={SYNTAXES} value={syntax} onChange={setSyntax} />
      </div>
      {(a.error ?? b.error) && <p className={styles.error}>{(a.error ?? b.error)!.message}</p>}
      {ready && !changed && <p className={styles.note}>No differences in this syntax.</p>}
      {ready && changed && (
        <section className={styles.table} aria-label="Differences">
          {hunks(rows).map((h, at) => {
            if ("rows" in h) return h.rows.map(row);
            if (open.has(`${tag}:${at}`)) return h.folded.map(row);
            return (
              <button
                key={`fold ${h.folded[0].left}`}
                type="button"
                className={styles.fold}
                onClick={() => setOpen(new Set(open).add(`${tag}:${at}`))}
              >
                {h.folded.length} unchanged lines
              </button>
            );
          })}
        </section>
      )}
    </section>
  );
}
