import { expect, test } from "vitest";
import { commandFor, shortcutText } from "./commands";

const press = (key: string, mods: { ctrl?: boolean; meta?: boolean; alt?: boolean } = {}) => ({
  key,
  ctrlKey: !!mods.ctrl,
  metaKey: !!mods.meta,
  altKey: !!mods.alt,
});

test("a shortcut finds its command, with Cmd as Ctrl and in either case", () => {
  expect(commandFor(press("b", { ctrl: true }))?.name).toBe("Toggle sidebar");
  expect(commandFor(press("B", { meta: true }))?.name).toBe("Toggle sidebar");
  expect(commandFor(press("ArrowLeft", { alt: true }))?.name).toBe("Go back");
  expect(commandFor(press("b"))).toBeUndefined();
  expect(commandFor(press("b", { ctrl: true, alt: true }))).toBeUndefined();
});

test("shortcuts read as the keys to press", () => {
  expect(shortcutText({ key: "j", ctrl: true })).toBe("Ctrl J");
  expect(shortcutText({ key: "ArrowRight", alt: true })).toBe("Alt →");
});
