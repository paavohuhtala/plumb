import type { ButtonHTMLAttributes } from "react";
import styles from "./LinkButton.module.css";

/** A button that reads as a link in running text: it goes somewhere in the IDE, not to a URL. */
export function LinkButton({ className, ...props }: ButtonHTMLAttributes<HTMLButtonElement>) {
  return <button type="button" className={className ? `${styles.link} ${className}` : styles.link} {...props} />;
}
