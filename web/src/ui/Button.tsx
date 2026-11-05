import type { ButtonHTMLAttributes } from "react";
import { Icon, type IconName } from "./Icon";
import styles from "./Button.module.css";

type Props = ButtonHTMLAttributes<HTMLButtonElement> & {
  icon?: IconName;
  /** `primary` is the tangerine button for the main action; `quiet` has no border until hovered. */
  variant?: "normal" | "primary" | "quiet";
};

/** A raised pill button. */
export function Button({ icon, variant = "normal", className, children, ...rest }: Props) {
  return (
    <button
      type="button"
      {...rest}
      className={[styles.button, className].filter(Boolean).join(" ")}
      data-variant={variant}
    >
      {icon && <Icon name={icon} size={14} />}
      {children}
    </button>
  );
}
