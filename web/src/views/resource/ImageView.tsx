// A texture as an image: its size, pixel format and mip levels, any level at fit, actual or double size, over a
// checkerboard so alpha shows. A cube map shows its first face.
import { useState } from "react";
import { useImage, useTexture } from "../../lib/queries";
import { useObjectUrl } from "../../ui/objectUrl";
import { Segmented } from "../../ui/Segmented";
import styles from "./ImageView.module.css";
import { Note } from "../../ui/Note";

const ZOOMS = [
  ["fit", "Fit"],
  ["1", "1×"],
  ["2", "2×"],
] as const;

type Zoom = (typeof ZOOMS)[number][0];

export function ImageView({ resourceKey, copy = null }: { resourceKey: string; copy?: string | null }) {
  const texture = useTexture(resourceKey, copy);
  const [mip, setMip] = useState(0);
  const [zoom, setZoom] = useState<Zoom>("fit");
  const image = useImage(resourceKey, copy, mip, !!texture.data);
  const url = useObjectUrl(image.data);
  const t = texture.data;
  if (texture.error)
    return (
      <Note kind="error" className={styles.note}>
        {texture.error.message}
      </Note>
    );
  if (!t)
    return (
      <Note kind="loading" className={styles.note}>
        Loading
      </Note>
    );
  const level = t.mips[mip] ?? { width: t.width, height: t.height };
  const scale = zoom === "fit" ? undefined : Number(zoom);
  return (
    <div className={styles.image}>
      <div className={styles.controls}>
        <span>
          {t.width} × {t.height}, {t.format}
          {t.images > 1 && ", cube map, first face"}
        </span>
        {t.mips.length > 1 && (
          <select
            className={styles.pick}
            aria-label="Mip level"
            value={mip}
            onChange={(e) => setMip(Number(e.target.value))}
          >
            {t.mips.map((m, i) => (
              // Levels are their place in the list, the full size first.
              // oxlint-disable-next-line react/no-array-index-key
              <option key={i} value={i}>
                {i === 0 ? "Full size" : `Level ${i}`}, {m.width} × {m.height}
              </option>
            ))}
          </select>
        )}
        <Segmented label="Zoom" options={ZOOMS} value={zoom} onChange={setZoom} />
      </div>
      {image.error && (
        <Note kind="error" className={styles.note}>
          {image.error.message}
        </Note>
      )}
      <div className={styles.stage} data-fit={zoom === "fit" || undefined}>
        {url ? (
          <img
            src={url}
            alt={t.name}
            width={scale ? level.width * scale : undefined}
            height={scale ? level.height * scale : undefined}
            className={styles.picture}
          />
        ) : (
          !image.error && (
            <Note kind="loading" className={styles.note}>
              Decoding
            </Note>
          )
        )}
      </div>
    </div>
  );
}
