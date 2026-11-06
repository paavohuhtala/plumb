// A resource's contents: a texture as its image, its text form (TOML, .sasm), or its bytes. A texture opens on its
// image, a resource without a text form on its bytes, and why it has none shows above them.
import { useState } from "react";
import { useRead } from "../../lib/queries";
import { Segmented } from "../../ui/Segmented";
import { HexView } from "./HexView";
import { ImageView } from "./ImageView";
import styles from "./Contents.module.css";

type View = "image" | "text" | "bytes";

const VIEWS = [
  ["text", "Text"],
  ["bytes", "Bytes"],
] as const;

const TEXTURE_VIEWS = [["image", "Image"], ...VIEWS] as const;

/** Whether a key names a texture, which has an image to show. */
export const isTexture = (key: string) => /^plumb:TXTR\//i.test(key);

export function Contents({ resourceKey }: { resourceKey: string }) {
  const texture = isTexture(resourceKey);
  const read = useRead(resourceKey);
  const [picked, setPicked] = useState<View | null>(null);
  const text = read.data?.text ?? null;
  const view: View = picked ?? (texture ? "image" : read.data && text === null ? "bytes" : "text");
  return (
    <section className={styles.contents} aria-label="Contents">
      <div className={styles.controls}>
        <Segmented<View> label="Contents" options={texture ? TEXTURE_VIEWS : VIEWS} value={view} onChange={setPicked} />
        {read.data && (
          <span className={styles.dim}>
            {read.data.size.toLocaleString("en-US")} bytes
            {read.data.note ? `, ${read.data.note}` : ""}
          </span>
        )}
      </div>
      {read.error && <p className={styles.error}>{read.error.message}</p>}
      {view === "image" && <ImageView resourceKey={resourceKey} />}
      {view === "text" &&
        read.data &&
        (text === null ? <p className={styles.dim}>No text form.</p> : <pre className={styles.text}>{text}</pre>)}
      {view === "bytes" && <HexView resourceKey={resourceKey} />}
    </section>
  );
}
