import { Icon } from "./Icon";
import styles from "./SearchField.module.css";

/** A text field with a search icon, for filtering lists; its label is its placeholder and accessible name. */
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
        spellCheck={false}
      />
    </label>
  );
}
