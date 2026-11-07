// A pattern's swatch: its texture drawn flat, a floor repeating at its scale. With `game`, the game's own thumbnail
// of the pattern where a pack ships one. The half-size level of the texture is enough for a card; a texture with one
// level only is drawn at full size.
import type { PatternSummary } from "../../api/PatternSummary";
import { useImage, usePatternThumbnail } from "../../lib/queries";
import { useObjectUrl } from "../../ui/objectUrl";
import { swatchStyle } from "./patterns";
import styles from "./PatternSwatch.module.css";

/** The swatch of `pattern`, `size` pixels tall; a quiet tile where the texture isn't loaded. */
export function PatternSwatch({
  pattern,
  size,
  game = false,
}: {
  pattern: PatternSummary;
  size: number;
  game?: boolean;
}) {
  const seed = usePatternThumbnail(pattern.uri, game && pattern.thumbnail);
  const seedUrl = useObjectUrl(seed.data);
  // The texture is drawn when the game has no thumbnail, or its cache didn't answer.
  const textured = !game || !pattern.thumbnail || seed.isError;
  const key = pattern.texture_key ?? "";
  const half = useImage(key, null, 1, !!key && textured);
  const full = useImage(key, null, 0, !!key && textured && half.isError);
  const url = useObjectUrl(half.data ?? full.data);
  if (seedUrl) {
    return (
      <span className={styles.thumb} aria-hidden="true" style={{ width: size, height: size }}>
        <img src={seedUrl} alt="" width={size} height={size} />
      </span>
    );
  }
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
