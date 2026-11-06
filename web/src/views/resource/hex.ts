// Reading bytes for a hex view: rows of 16, printable ASCII, and the little-endian values at an offset.

export const ROW = 16;

export const hexByte = (b: number) => b.toString(16).toUpperCase().padStart(2, "0");

/** An offset as hex, wide enough for the whole resource. */
export const offsetText = (offset: number, size: number) =>
  offset
    .toString(16)
    .toUpperCase()
    .padStart(Math.max(4, size.toString(16).length), "0");

/** A byte as ASCII, or a dot where it isn't printable. */
export const asciiChar = (b: number) => (b >= 0x20 && b < 0x7f ? String.fromCharCode(b) : ".");

/** The little-endian values starting at `offset`; a value that would run past the end is null. */
export function valuesAt(bytes: Uint8Array, offset: number) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const fits = (n: number) => offset >= 0 && offset + n <= bytes.length;
  return {
    u8: fits(1) ? view.getUint8(offset) : null,
    i8: fits(1) ? view.getInt8(offset) : null,
    u16: fits(2) ? view.getUint16(offset, true) : null,
    i16: fits(2) ? view.getInt16(offset, true) : null,
    u32: fits(4) ? view.getUint32(offset, true) : null,
    i32: fits(4) ? view.getInt32(offset, true) : null,
    f32: fits(4) ? view.getFloat32(offset, true) : null,
  };
}

/** Where a cursor moves on a key, kept within the bytes; null for a key that doesn't move it. */
export function moveCursor(cursor: number, key: string, size: number, page: number): number | null {
  const step: Record<string, number> = {
    ArrowLeft: -1,
    ArrowRight: 1,
    ArrowUp: -ROW,
    ArrowDown: ROW,
    PageUp: -ROW * page,
    PageDown: ROW * page,
  };
  if (key === "Home") return 0;
  if (key === "End") return Math.max(0, size - 1);
  if (!(key in step)) return null;
  return Math.min(Math.max(0, cursor + step[key]), Math.max(0, size - 1));
}
