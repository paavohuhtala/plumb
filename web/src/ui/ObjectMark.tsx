// An object's small thumbnail beside its name in a list, asked for once the row scrolls into view. Without a
// thumbnail it shows `fallback`, or keeps the space empty so names stay aligned.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useThumbnail } from "../lib/queries";
import { useObjectUrl } from "./objectUrl";
import styles from "./ObjectMark.module.css";

/** Whether the element has come into view, once; true where the browser can't tell. */
function useSeen(ref: React.RefObject<HTMLElement | null>): boolean {
  const [seen, setSeen] = useState(typeof IntersectionObserver === "undefined");
  useEffect(() => {
    const el = ref.current;
    if (seen || !el) return undefined;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) setSeen(true);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, seen]);
  return seen;
}

export function ObjectMark({ objectKey, size, fallback }: { objectKey: string; size: number; fallback?: ReactNode }) {
  const ref = useRef<HTMLSpanElement>(null);
  const thumb = useThumbnail(objectKey, useSeen(ref));
  const url = useObjectUrl(thumb.data);
  return (
    <span ref={ref} className={styles.mark} style={{ width: size, height: size }}>
      {url ? <img src={url} alt="" width={size} height={size} /> : fallback}
    </span>
  );
}
