import { icons, type IconName } from "./icons";
import styles from "./Icon.module.css";

/** A Pearl icon, drawn in the current text colour; decorative unless given a label. */
export function Icon({ name, size, label }: { name: IconName; size?: number; label?: string }) {
  const [viewBox, body] = icons[name];
  return (
    <svg
      className={styles.icon}
      viewBox={viewBox}
      style={size ? { width: size, height: size } : undefined}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      // The bodies are the mockups' static SVG markup, from icons.ts.
      dangerouslySetInnerHTML={{ __html: body }}
    />
  );
}

export type { IconName };
