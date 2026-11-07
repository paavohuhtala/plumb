// What a list leaves out: "and 3 more" at the end of a line of names, "12 more" under a list, or, when the rest can't
// be shown here, a note that says how many there are. With `onShow` it is a button that shows them.
import { num } from "../lib/format";
import { LinkButton } from "./LinkButton";
import styles from "./ShowMore.module.css";

export function ShowMore({
  count,
  what = "",
  inline = false,
  onShow,
  className,
}: {
  /** How many are left out. */
  count: number;
  /** What they are, after "more": "callers and runs". */
  what?: string;
  /** Continues a line of names, so it reads "and 3 more". */
  inline?: boolean;
  /** Shows the rest. Without it the rest isn't available here, and this only says so. */
  onShow?: () => void;
  className?: string;
}) {
  if (count <= 0) return null;
  const more = `${num(count)} more${what ? ` ${what}` : ""}`;
  if (onShow)
    return (
      <LinkButton className={className} onClick={onShow}>
        {inline ? `and ${more}` : more}
      </LinkButton>
    );
  const classes = [styles.note, className].filter(Boolean).join(" ");
  return inline ? <span className={classes}>and {more}</span> : <p className={classes}>And {more}</p>;
}
