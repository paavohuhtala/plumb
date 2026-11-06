import type { SelectHTMLAttributes } from "react";
import styles from "./Select.module.css";

/** A native drop-down in the toolbar style. */
export function Select({ className, ...props }: SelectHTMLAttributes<HTMLSelectElement>) {
  return <select className={className ? `${styles.select} ${className}` : styles.select} {...props} />;
}
