// Numbers as the UI writes them: grouped the English way whatever the browser's locale, and hex in upper case.

export const num = (x: number) => x.toLocaleString("en-US");

/** `x` things, in the singular for one: `count(3, "package")` is "3 packages". */
export const count = (x: number, one: string, many = `${one}s`) => `${num(x)} ${x === 1 ? one : many}`;

/** Hex digits, upper case, padded to `width`: a group or instance in a key's column. */
export const hexDigits = (x: number, width = 8) => x.toString(16).toUpperCase().padStart(width, "0");

/** A number as 0x hex, padded to `width` digits. */
export const hex = (x: number, width = 4) => `0x${hexDigits(x, width)}`;
