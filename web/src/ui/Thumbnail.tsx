// An object's thumbnail, the game's own from the packs' seed caches, or a quiet placeholder where it has none.
import { useThumbnail } from "../lib/queries";
import { Icon } from "./Icon";
import { useObjectUrl } from "./objectUrl";
import styles from "./Thumbnail.module.css";

/** The thumbnail of the object definition `objectKey` (an OBJD key), `size` pixels square; with `hideEmpty`,
 *  nothing where there is none. With `onOpen` it is a button that opens the object in 3D, and shows its
 *  placeholder where there is no thumbnail. */
export function Thumbnail({
  objectKey,
  size,
  hideEmpty,
  onOpen,
}: {
  objectKey: string;
  size: number;
  hideEmpty?: boolean;
  onOpen?: () => void;
}) {
  const thumb = useThumbnail(objectKey);
  const url = useObjectUrl(thumb.data);
  if (hideEmpty && !url && !onOpen) return null;
  const tile = (
    <span className={styles.thumb} style={{ width: size, height: size }} data-empty={!url || undefined}>
      {url && <img src={url} alt="" width={size} height={size} />}
    </span>
  );
  if (!onOpen) return tile;
  return (
    <button type="button" className={styles.open} title="Open in 3D" aria-label="Open in 3D" onClick={onOpen}>
      {tile}
      <Icon name="view3d" size={Math.min(18, Math.round(size / 4))} />
    </button>
  );
}
