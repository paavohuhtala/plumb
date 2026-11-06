// The inline editor under a line of code for one annotation: a node's comment, or a variable's name or type.
// Enter saves, an empty value removes the entry, and Escape leaves it as it was.
import { useState, type KeyboardEvent } from "react";
import { errorMessage } from "../../client";
import styles from "./CodeView.module.css";

/** An annotation being edited: what it is, the line it sits under, and its value so far. */
export type Edit = { address: string; field: "comment" | "name" | "type"; line: number; label: string; value: string };

export function AnnotationEditor({
  edit,
  indent,
  onSave,
  onCancel,
}: {
  edit: Edit;
  indent: number;
  onSave: (value: string) => Promise<void>;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(edit.value);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const onKeyDown = async (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onCancel();
    } else if (e.key === "Enter") {
      e.preventDefault();
      setBusy(true);
      try {
        await onSave(value);
      } catch (failure) {
        setError(errorMessage(failure));
        setBusy(false);
      }
    }
  };
  return (
    <div className={styles.edit} style={{ paddingLeft: `calc(${indent}ch + 2px)` }}>
      <input
        // The editor opens on a key or a click that asks for it, so it takes focus.
        // oxlint-disable-next-line jsx-a11y/no-autofocus
        autoFocus
        aria-label={edit.label}
        placeholder={edit.label}
        value={value}
        disabled={busy}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={onKeyDown}
      />
      {error && (
        <span className={styles.editError} role="alert">
          {error}
        </span>
      )}
    </div>
  );
}
