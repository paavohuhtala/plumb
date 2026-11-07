// Two copies of a resource that has no text form, compared as bytes: how many differ and how big the two are, and when
// the changed span is small enough to read, a hex dump of it side by side with the bytes that differ marked. A large
// change gets only the summary, since a long hex diff says nothing. Types that deserve better, such as meshes and
// textures, will get their own viewer ahead of this one.
import { useBytesDiff } from "../../lib/queries";
import { hexDigits, num } from "../../lib/format";
import { Note } from "../../ui/Note";
import type { BytesDiff } from "../../api/BytesDiff";
import type { DiffSide } from "./side";
import styles from "./Diff.module.css";

const ROW = 16;

/** A hex string as its bytes, two digits each. */
const bytesOf = (hex: string) => hex.match(/../g) ?? [];

/** A byte as the character it shows in the text column: printable ASCII, else a dot. */
const asciiOf = (byte: string) => {
  const n = parseInt(byte, 16);
  return n >= 0x20 && n < 0x7f ? String.fromCharCode(n) : ".";
};

/** "Binary resource, 4,878 bytes differ (14,449 vs 9,571 bytes)". */
export const bytesSummary = (d: BytesDiff) =>
  `Binary resource, ${d.differing === 1 ? "1 byte differs" : `${num(d.differing)} bytes differ`} (${num(d.a_size)} vs ${num(d.b_size)} bytes)`;

/** One side's row of a dump: its bytes and their text, those in `[from, to)` marked. */
function Cells({ bytes, at, from, to }: { bytes: string[]; at: number; from: number; to: number }) {
  return (
    <>
      <td className={styles.hex}>
        {bytes.map((b, i) => (
          // A row is a fixed run of bytes, so a position is its identity.
          // oxlint-disable-next-line react/no-array-index-key
          <span key={i} data-changed={(at + i >= from && at + i < to) || undefined}>
            {b}
          </span>
        ))}
      </td>
      <td className={styles.ascii}>
        {bytes.map((b, i) => (
          // oxlint-disable-next-line react/no-array-index-key
          <span key={i} data-changed={(at + i >= from && at + i < to) || undefined}>
            {asciiOf(b)}
          </span>
        ))}
      </td>
    </>
  );
}

function Dump({ d }: { d: BytesDiff }) {
  const w = d.window!;
  const [a, b] = [bytesOf(w.a), bytesOf(w.b)];
  const rows = Math.ceil(Math.max(a.length, b.length) / ROW);
  return (
    <table className={`${styles.table} ${styles.dump}`} aria-label="Bytes that differ">
      <thead>
        <tr>
          <th>Offset</th>
          <th colSpan={2}>Left</th>
          <th colSpan={2}>Right</th>
        </tr>
      </thead>
      <tbody>
        {Array.from({ length: rows }, (_, r) => {
          const at = w.offset + r * ROW;
          return (
            <tr key={at}>
              <th scope="row" className={styles.offset}>
                {hexDigits(at)}
              </th>
              <Cells bytes={a.slice(r * ROW, (r + 1) * ROW)} at={at} from={d.from} to={d.from + d.a_span} />
              <Cells bytes={b.slice(r * ROW, (r + 1) * ROW)} at={at} from={d.from} to={d.from + d.b_span} />
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

export function BinaryDiff({ left, right }: { left: DiffSide; right: DiffSide }) {
  const diff = useBytesDiff([left.key, left.copy], [right.key, right.copy]);
  if (diff.error)
    return (
      <Note kind="error" className={styles.note}>
        {diff.error.message}
      </Note>
    );
  if (!diff.data)
    return (
      <Note kind="loading" className={styles.note}>
        Comparing bytes
      </Note>
    );
  const d = diff.data;
  if (d.differing === 0 && d.a_size === d.b_size) return <Note className={styles.note}>No differences.</Note>;
  return (
    <section className={styles.diff} aria-label="Differences">
      <p className={styles.note}>{bytesSummary(d)}</p>
      {d.window && <Dump d={d} />}
    </section>
  );
}
