import { useState, type ReactNode } from "react";
import styles from "./Section.module.css";

/** A collapsible section of a sidebar, with a count beside its title. */
export function Section({
  title,
  count,
  defaultOpen = true,
  children,
}: {
  title: string;
  count?: ReactNode;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div role="group" className={styles.section} aria-label={title}>
      <button type="button" className={styles.head} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className={styles.twisty}>{open ? "▾" : "▸"}</span>
        {title}
        {count !== undefined && <span className={styles.count}>{count}</span>}
      </button>
      {open && children}
    </div>
  );
}
