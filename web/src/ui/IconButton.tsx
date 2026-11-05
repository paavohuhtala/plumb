import type { ButtonHTMLAttributes } from "react";
import { Icon, type IconName } from "./Icon";
import styles from "./IconButton.module.css";

type Props = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> & {
  icon: IconName;
  label: string;
  /** `activity` is the larger button of the activity bar. */
  size?: "normal" | "activity";
  /** Shows a lime dot in the corner, for something live. */
  dot?: boolean;
};

/** A borderless button showing only an icon; its label is its accessible name and tooltip. */
export function IconButton({ icon, label, size = "normal", dot, className, ...rest }: Props) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      {...rest}
      className={[styles.button, className].filter(Boolean).join(" ")}
      data-size={size}
      data-dot={dot || undefined}
    >
      <Icon name={icon} />
    </button>
  );
}
