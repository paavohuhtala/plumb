import { icons, type IconName } from "./icons";
import styles from "./Icon.module.css";

/** An icon in the current text colour, with Pearl's lighter stroke (Lucide's default is 2); decorative unless given a label. */
export function Icon({ name, size = 16, label }: { name: IconName; size?: number; label?: string }) {
  const Glyph = icons[name];
  return (
    <Glyph
      className={styles.icon}
      size={size}
      strokeWidth={1.75}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    />
  );
}

export type { IconName };
