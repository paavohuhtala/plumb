// Numbers as the UI writes them: grouped the English way whatever the browser's locale, and hex in upper case.

export const num = (x: number) => x.toLocaleString("en-US");

/** `x` things, in the singular for one: `count(3, "package")` is "3 packages". */
export const count = (x: number, one: string, many = `${one}s`) => `${num(x)} ${x === 1 ? one : many}`;

/**
 * How much of a list is shown, against what the daemon has: `matching` of the `loaded` items match a filter, and
 * `total` is how many the daemon has. "First 10,000 of 12,345 resources" says the rest wasn't loaded.
 */
export function listCount(matching: number, loaded: number, total: number, one: string, many = `${one}s`): string {
  const cut = total > loaded;
  if (matching === loaded) return cut ? `First ${num(loaded)} of ${count(total, one, many)}` : count(total, one, many);
  return cut
    ? `${num(matching)} of the first ${num(loaded)}, ${num(total)} in all`
    : `${num(matching)} of ${num(loaded)}`;
}

/** Hex digits, upper case, padded to `width`: a group or instance in a key's column. */
export const hexDigits = (x: number, width = 8) => x.toString(16).toUpperCase().padStart(width, "0");

/** A number as 0x hex, padded to `width` digits. */
export const hex = (x: number, width = 4) => `0x${hexDigits(x, width)}`;
