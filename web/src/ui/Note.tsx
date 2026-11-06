// A line in place of content: that it is loading, why it failed, or that there is nothing to show. Where it sits
// sets its padding through `className`.
import type { ReactNode } from "react";
import styles from "./Note.module.css";

export type NoteKind = "loading" | "error" | "empty";

export function Note({
  kind = "empty",
  className,
  children,
}: {
  kind?: NoteKind;
  className?: string;
  children: ReactNode;
}) {
  return (
    <p
      className={className ? `${styles.note} ${className}` : styles.note}
      data-kind={kind}
      role={kind === "error" ? "alert" : undefined}
      aria-busy={kind === "loading" || undefined}
    >
      {children}
    </p>
  );
}

/** A query's loading or error note, or nothing once it has its data. */
export function QueryState({
  query,
  loading = "Loading",
  className,
}: {
  query: { isPending: boolean; error: Error | null };
  loading?: string;
  className?: string;
}) {
  if (query.error)
    return (
      <Note kind="error" className={className}>
        {query.error.message}
      </Note>
    );
  if (query.isPending)
    return (
      <Note kind="loading" className={className}>
        {loading}
      </Note>
    );
  return null;
}
