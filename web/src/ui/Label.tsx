import type { ReactNode } from "react";
import styles from "./Label.module.css";

/** The small uppercase Unbounded label that heads sidebars and sections. */
export function Label({ children, as: Tag = "span" }: { children: ReactNode; as?: "span" | "h2" | "h3" }) {
  return <Tag className={styles.label}>{children}</Tag>;
}
