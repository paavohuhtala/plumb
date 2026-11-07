// A resource's contents: a texture as its image, a material as its properties and textures, a catalog record as its
// properties and pattern, its text form (TOML, .sasm), or its bytes. A texture, material or record opens on its own
// view, a resource without a text form on its bytes, and why it has none shows above them.
import { useState } from "react";
import { useRead } from "../../lib/queries";
import { Segmented } from "../../ui/Segmented";
import { HexView } from "./HexView";
import { ImageView } from "./ImageView";
import { MaterialView } from "./MaterialView";
import { RecordView } from "./RecordView";
import styles from "./Contents.module.css";
import { num } from "../../lib/format";
import { Note } from "../../ui/Note";

type View = "image" | "material" | "record" | "text" | "bytes";

const VIEWS = [
  ["text", "Text"],
  ["bytes", "Bytes"],
] as const;

const TEXTURE_VIEWS = [["image", "Image"], ...VIEWS] as const;
const MATERIAL_VIEWS = [["material", "Material"], ...VIEWS] as const;
const RECORD_VIEWS = [["record", "Record"], ...VIEWS] as const;

/** Whether a key names a texture, which has an image to show. */
export const isTexture = (key: string) => /^plumb:TXTR\//i.test(key);

/** Whether a key names a material definition, which has properties and textures to show. */
export const isMaterial = (key: string) => /^plumb:TXMT\//i.test(key);

/** Whether a key names a catalog record, a property set the game lists in a catalog: a floor, wall, fence or other
 *  pattern (XOBJ types). */
export const isRecord = (key: string) => /^plumb:(CCA8E925|2CB230B8|ACA8EA06|4DCADB7E)\//i.test(key);

export function Contents({ resourceKey }: { resourceKey: string }) {
  const texture = isTexture(resourceKey);
  const material = isMaterial(resourceKey);
  const record = isRecord(resourceKey);
  const read = useRead(resourceKey);
  const [picked, setPicked] = useState<View | null>(null);
  const text = read.data?.text ?? null;
  const first: View = texture
    ? "image"
    : material
      ? "material"
      : record
        ? "record"
        : read.data && text === null
          ? "bytes"
          : "text";
  const view: View = picked ?? first;
  return (
    <section className={styles.contents} aria-label="Contents">
      <div className={styles.controls}>
        <Segmented<View>
          label="Contents"
          options={texture ? TEXTURE_VIEWS : material ? MATERIAL_VIEWS : record ? RECORD_VIEWS : VIEWS}
          value={view}
          onChange={setPicked}
        />
        {read.data && (
          <span className={styles.dim}>
            {num(read.data.size)} bytes
            {read.data.note ? `, ${read.data.note}` : ""}
          </span>
        )}
      </div>
      {read.error && <Note kind="error">{read.error.message}</Note>}
      {view === "image" && <ImageView resourceKey={resourceKey} />}
      {view === "material" && <MaterialView resourceKey={resourceKey} />}
      {view === "record" && <RecordView resourceKey={resourceKey} />}
      {view === "text" &&
        read.data &&
        (text === null ? <p className={styles.dim}>No text form.</p> : <pre className={styles.text}>{text}</pre>)}
      {view === "bytes" && <HexView resourceKey={resourceKey} />}
    </section>
  );
}
