import { Icon } from "./Icon";
import styles from "./SearchField.module.css";

/** A text field with a search icon, for filtering lists; its label is its placeholder and accessible name. Escape
 *  clears it. */
export function SearchField({
  label,
  value,
  onChange,
  className,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  className?: string;
}) {
  return (
    <label className={[styles.field, className].filter(Boolean).join(" ")}>
      <Icon name="filter" size={14} />
      <input
        type="search"
        aria-label={label}
        placeholder={label}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          // Escape clears the filter, as in the palette; with nothing typed it goes on to whatever listens.
          if (e.key === "Escape" && value) {
            e.stopPropagation();
            onChange("");
          }
        }}
        spellCheck={false}
      />
    </label>
  );
}
