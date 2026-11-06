// An object's thumbnail, the game's own from the packs' seed caches, or a quiet placeholder where it has none.
import { useThumbnail } from "../lib/queries";
import { useObjectUrl } from "./objectUrl";
import styles from "./Thumbnail.module.css";

/** The thumbnail of the object definition `objectKey` (an OBJD key), `size` pixels square; with `hideEmpty`,
 *  nothing where there is none. */
export function Thumbnail({ objectKey, size, hideEmpty }: { objectKey: string; size: number; hideEmpty?: boolean }) {
  const thumb = useThumbnail(objectKey);
  const url = useObjectUrl(thumb.data, "image/jpeg");
  if (hideEmpty && !url) return null;
  return (
    <span className={styles.thumb} style={{ width: size, height: size }} data-empty={!url || undefined}>
      {url && <img src={url} alt="" width={size} height={size} />}
    </span>
  );
}
