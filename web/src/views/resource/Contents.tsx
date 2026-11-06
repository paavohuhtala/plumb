// A resource's contents: its text form (TOML, .sasm), or its bytes. A resource without a text form opens on its
// bytes, and why it has none shows above them.
import { useState } from "react";
import { useRead } from "../../lib/queries";
import { Segmented } from "../../ui/Segmented";
import { HexView } from "./HexView";
import styles from "./Contents.module.css";

const VIEWS = [
  ["text", "Text"],
  ["bytes", "Bytes"],
] as const;

export function Contents({ resourceKey }: { resourceKey: string }) {
  const read = useRead(resourceKey);
  const [picked, setPicked] = useState<"text" | "bytes" | null>(null);
  const text = read.data?.text ?? null;
  const view = picked ?? (read.data && text === null ? "bytes" : "text");
  return (
    <section className={styles.contents} aria-label="Contents">
      <div className={styles.controls}>
        <Segmented label="Contents" options={VIEWS} value={view} onChange={setPicked} />
        {read.data && (
          <span className={styles.dim}>
            {read.data.size.toLocaleString("en-US")} bytes
            {read.data.note ? `, ${read.data.note}` : ""}
          </span>
        )}
      </div>
      {read.error && <p className={styles.error}>{read.error.message}</p>}
      {view === "text" &&
        read.data &&
        (text === null ? <p className={styles.dim}>No text form.</p> : <pre className={styles.text}>{text}</pre>)}
      {view === "bytes" && <HexView resourceKey={resourceKey} />}
    </section>
  );
}
