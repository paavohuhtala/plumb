// Whether Go to anything is open. Ctrl+P and the title bar open it.
import { create } from "zustand";

export const usePalette = create<{ open: boolean }>()(() => ({ open: false }));

export const setPaletteOpen = (open: boolean) => usePalette.setState({ open });
