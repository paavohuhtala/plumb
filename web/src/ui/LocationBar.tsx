import type { ReactNode } from "react";
import { Icon } from "./Icon";
import styles from "./LocationBar.module.css";

export type Crumb = { name: string; onClick?: () => void };

/** The strip at the top of an editor: breadcrumbs to where the tab is, the last one being the tab itself, and
 *  controls such as a view switcher at the end. */
export function LocationBar({ crumbs, children }: { crumbs: Crumb[]; children?: ReactNode }) {
  return (
    <div className={styles.bar}>
      <nav className={styles.crumbs} aria-label="Location">
        {crumbs.map((c, i) => (
          // Crumbs are a path, so a name can repeat only at another depth.
          // oxlint-disable-next-line react/no-array-index-key
          <span key={i} className={styles.crumb}>
            {i > 0 && <Icon name="right" size={10} />}
            <button
              type="button"
              aria-current={i === crumbs.length - 1 ? "page" : undefined}
              disabled={!c.onClick}
              onClick={c.onClick}
            >
              {c.name}
            </button>
          </span>
        ))}
      </nav>
      {children && <div className={styles.tools}>{children}</div>}
    </div>
  );
}
