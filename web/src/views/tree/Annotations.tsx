// The inspector's Annotations section for a tree: the comment on the selected node, and the name and type of the
// variable last clicked. A field saves on Enter or when it loses focus; emptying it removes the entry. The graph asks
// for the comment field with ;.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { Source } from "../../api/Source";
import {
  annotate,
  commentsOf,
  isVariable,
  nodeAddress,
  refetchSources,
  slotOf,
  useCommentRequest,
  variablesOf,
} from "../../lib/annotations";
import { Label } from "../../ui/Label";
import styles from "./Annotations.module.css";

function Field({
  label,
  address,
  field,
  value,
  treeKey,
  focusAt,
}: {
  label: string;
  address: string;
  field: "comment" | "name" | "type";
  value: string;
  treeKey: string;
  /** Takes focus whenever this changes to a later time, as a request from another view. */
  focusAt?: number;
}) {
  const client = useQueryClient();
  const [draft, setDraft] = useState(value);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (focusAt) input.current?.focus();
  }, [focusAt]);
  const [error, setError] = useState<string | null>(null);
  const save = async () => {
    if (draft.trim() === value.trim()) return;
    try {
      await annotate({ address, field, value: draft });
      setError(null);
      await refetchSources(client, treeKey);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter") {
      e.preventDefault();
      void save();
    } else if (e.key === "Escape") setDraft(value);
  };
  return (
    <label className={styles.field}>
      <span>{label}</span>
      <input
        ref={input}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={onKeyDown}
        onBlur={() => void save()}
      />
      {error && <span className={styles.error}>{error}</span>}
    </label>
  );
}

export function Annotations({
  source,
  node,
  variable,
}: {
  source: Source;
  node: number | undefined;
  variable: string | null;
}) {
  const a = source.annotations;
  const v = variable && isVariable(variable) ? variable : null;
  const request = useCommentRequest();
  if (node === undefined && !v && !a?.stale) return null;
  const stored = v ? variablesOf(source).get(v) : undefined;
  return (
    <section className={styles.section} aria-label="Annotations">
      <Label as="h2">Annotations</Label>
      {a?.stale && <p className={styles.stale}>Written against another copy of this tree, so not applied.</p>}
      {node !== undefined && (
        <Field
          // A new node or a new stored value starts a new draft.
          key={`n${node} ${commentsOf(source).get(node) ?? ""}`}
          label={`Comment on node ${node}`}
          address={nodeAddress(source.key, node)}
          field="comment"
          value={commentsOf(source).get(node) ?? ""}
          treeKey={source.key}
          focusAt={request.node === node ? request.at : undefined}
        />
      )}
      {v && (
        <>
          <Field
            key={`${v} name ${stored?.name ?? ""}`}
            label={`Name of ${slotOf(v)}`}
            address={v}
            field="name"
            value={stored?.name ?? ""}
            treeKey={source.key}
          />
          <Field
            key={`${v} type ${stored?.type ?? ""}`}
            label={`Type of ${slotOf(v)}`}
            address={v}
            field="type"
            value={stored?.type ?? ""}
            treeKey={source.key}
          />
        </>
      )}
    </section>
  );
}
