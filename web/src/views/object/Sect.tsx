import type { ReactNode } from "react";
import { Label } from "../../ui/Label";
import styles from "./ObjectPage.module.css";

/** A labelled section of an object view. */
export function Sect({ label, children }: { label: string; children: ReactNode }) {
  return (
    <section className={styles.sect} aria-label={label}>
      <Label as="h3">{label}</Label>
      {children}
    </section>
  );
}
