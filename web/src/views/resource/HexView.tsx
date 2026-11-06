// A resource's bytes in hex and ASCII, sixteen to a row, virtualized so megabyte textures scroll as fast as a BHAV.
// A click or the arrow keys move a cursor, and the little-endian values that start there show beside the bytes.
import { useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useBytes } from "../../lib/queries";
import { ROW, asciiChar, hexByte, moveCursor, offsetText, valuesAt } from "./hex";
import styles from "./HexView.module.css";
import { num } from "../../lib/format";
import { Note } from "../../ui/Note";

const ROW_HEIGHT = 20;

const fmt = (v: number | null, hex = false) =>
  v === null ? "" : hex ? `${v} (0x${v.toString(16).toUpperCase()})` : String(v);

export function HexView({ resourceKey, copy = null }: { resourceKey: string; copy?: string | null }) {
  const data = useBytes(resourceKey, copy);
  const bytes = useMemo(() => (data.data ? new Uint8Array(data.data) : undefined), [data.data]);
  const scroller = useRef<HTMLElement>(null);
  const [cursor, setCursor] = useState(0);
  const rows = bytes ? Math.ceil(bytes.length / ROW) : 0;
  // The rule is about the React Compiler, which this app doesn't use.
  // oxlint-disable-next-line react/incompatible-library
  const virtual = useVirtualizer({
    count: rows,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });

  if (data.error)
    return (
      <Note kind="error" className={styles.note}>
        {data.error.message}
      </Note>
    );
  if (!bytes)
    return (
      <Note kind="loading" className={styles.note}>
        Loading
      </Note>
    );
  if (!bytes.length) return <Note className={styles.note}>No bytes.</Note>;

  const pick = (e: MouseEvent) => {
    const cell = (e.target as HTMLElement).closest<HTMLElement>("[data-offset]");
    if (cell) setCursor(Number(cell.dataset.offset));
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? ROW_HEIGHT * 10) / ROW_HEIGHT) - 1);
    const to = moveCursor(cursor, e.key, bytes.length, page);
    if (to === null) return;
    e.preventDefault();
    setCursor(to);
    virtual.scrollToIndex(Math.floor(to / ROW));
  };
  const v = valuesAt(bytes, cursor);
  return (
    <div className={styles.hex}>
      {/* The bytes take focus for the arrow keys; a click picks a byte. */}
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions */}
      <section
        ref={scroller}
        className={styles.scroller}
        style={{ height: rows * ROW_HEIGHT + 10 }}
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        tabIndex={0}
        aria-label="Bytes"
        onKeyDown={onKeyDown}
        onClick={pick}
      >
        <div style={{ height: virtual.getTotalSize(), position: "relative" }}>
          {virtual.getVirtualItems().map((item) => {
            const start = item.index * ROW;
            const row = bytes.subarray(start, start + ROW);
            return (
              <div
                key={item.key}
                className={styles.row}
                style={{ transform: `translateY(${item.start}px)`, height: ROW_HEIGHT }}
              >
                <span className={styles.offset}>{offsetText(start, bytes.length)}</span>
                <span className={styles.bytes}>
                  {Array.from(row, (b, i) => (
                    <span key={i} data-offset={start + i} data-cursor={start + i === cursor || undefined}>
                      {hexByte(b)}
                    </span>
                  ))}
                </span>
                <span className={styles.ascii}>
                  {Array.from(row, (b, i) => (
                    <span key={i} data-offset={start + i} data-cursor={start + i === cursor || undefined}>
                      {asciiChar(b)}
                    </span>
                  ))}
                </span>
              </div>
            );
          })}
        </div>
      </section>
      <section aria-label="Values at the cursor">
        <dl className={styles.values}>
          <dt>Offset</dt>
          <dd>
            0x{cursor.toString(16).toUpperCase()} ({cursor}) of {num(bytes.length)} bytes
          </dd>
          <dt>u8</dt>
          <dd>{fmt(v.u8, true)}</dd>
          <dt>i8</dt>
          <dd>{fmt(v.i8)}</dd>
          <dt>u16</dt>
          <dd>{fmt(v.u16, true)}</dd>
          <dt>i16</dt>
          <dd>{fmt(v.i16)}</dd>
          <dt>u32</dt>
          <dd>{fmt(v.u32, true)}</dd>
          <dt>i32</dt>
          <dd>{fmt(v.i32)}</dd>
          <dt>f32</dt>
          <dd>{v.f32 === null ? "" : String(Number(v.f32.toPrecision(7)))}</dd>
        </dl>
      </section>
    </div>
  );
}
