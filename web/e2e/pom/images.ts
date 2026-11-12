import { expect, type Locator } from "@playwright/test";

/** Waits until an image has decoded, not only been inserted. */
export const expectImageLoaded = (img: Locator) =>
  expect.poll(() => img.evaluate((e) => (e as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
