import type { ReactNode } from "react";
import { Label } from "./Label";
import styles from "./SidePanel.module.css";

/** A sidebar or inspector: a labelled header and a scrolling body. */
export function SidePanel({
  title,
  actions,
  side,
  children,
}: {
  title: string;
  actions?: ReactNode;
  side: "left" | "right";
  children: ReactNode;
}) {
  return (
    <aside className={styles.side} data-side={side} aria-label={title}>
      <div className={styles.title}>
        <Label as="h2">{title}</Label>
        {actions}
      </div>
      <div className={styles.body}>{children}</div>
    </aside>
  );
}
