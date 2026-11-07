// A pattern's swatch: its texture drawn flat, a floor repeating at its scale. The half-size level is enough for a
// card; a texture with one level only is drawn at full size.
import type { PatternSummary } from "../../api/PatternSummary";
import { useImage } from "../../lib/queries";
import { useObjectUrl } from "../../ui/objectUrl";
import { swatchStyle } from "./patterns";
import styles from "./PatternSwatch.module.css";

/** The swatch of `pattern`, `size` pixels tall; a quiet tile where the texture isn't loaded. */
export function PatternSwatch({ pattern, size }: { pattern: PatternSummary; size: number }) {
  const key = pattern.texture_key ?? "";
  const half = useImage(key, null, 1, !!key);
  const full = useImage(key, null, 0, !!key && half.isError);
  const url = useObjectUrl(half.data ?? full.data);
  return (
    <span
      className={styles.swatch}
      aria-hidden="true"
      data-empty={!url || undefined}
      data-kind={pattern.kind}
      style={{ ...swatchStyle(pattern, size), backgroundImage: url ? `url("${url}")` : undefined }}
    />
  );
}
