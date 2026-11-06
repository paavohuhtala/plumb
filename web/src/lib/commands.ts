// The IDE's commands: one table that both the keyboard shortcuts and the palette's Commands come from.
import { navigate } from "../route";
import { goBack, goForward } from "./editors";
import { effectiveTheme, useLayout } from "./layout";
import { setPaletteOpen } from "./palette";

/** A key with Ctrl (or Cmd) or Alt held. `key` is a KeyboardEvent key, lower case for letters. */
export type Shortcut = { key: string; ctrl?: boolean; alt?: boolean };

export type IdeCommand = {
  name: string;
  shortcut?: Shortcut;
  run: () => void;
  /** Listed in the palette; opening the palette itself isn't. */
  listed?: boolean;
};

export const COMMANDS: IdeCommand[] = [
  { name: "Go to anything", shortcut: { key: "p", ctrl: true }, run: () => setPaletteOpen(true), listed: false },
  { name: "Toggle sidebar", shortcut: { key: "b", ctrl: true }, run: () => useLayout.getState().toggle("left") },
  { name: "Toggle bottom panel", shortcut: { key: "j", ctrl: true }, run: () => useLayout.getState().toggle("bottom") },
  { name: "Toggle inspector", run: () => useLayout.getState().toggle("right") },
  {
    name: "Switch light and dark",
    run: () => {
      const { theme, setTheme } = useLayout.getState();
      setTheme(effectiveTheme(theme) === "dark" ? "light" : "dark");
    },
  },
  { name: "Go back", shortcut: { key: "ArrowLeft", alt: true }, run: goBack },
  { name: "Go forward", shortcut: { key: "ArrowRight", alt: true }, run: goForward },
  { name: "Open your game", run: () => navigate({ view: "home" }) },
  { name: "Open the documentation", run: () => navigate({ view: "docs" }) },
];

const KEY_NAMES: Record<string, string> = { ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓" };

/** A shortcut as the UI writes it, such as "Ctrl B". */
export const shortcutText = (s: Shortcut) =>
  [s.ctrl && "Ctrl", s.alt && "Alt", KEY_NAMES[s.key] ?? s.key.toUpperCase()].filter(Boolean).join(" ");

/** The command a key press runs, if any. */
export function commandFor(e: { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean }) {
  const ctrl = e.ctrlKey || e.metaKey;
  return COMMANDS.find(
    ({ shortcut: s }) =>
      s && s.key === (s.key.length === 1 ? e.key.toLowerCase() : e.key) && !!s.ctrl === ctrl && !!s.alt === e.altKey,
  );
}
