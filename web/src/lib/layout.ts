// Which regions of the shell are open and what they show, kept across reloads.
import { create } from "zustand";
import { persist } from "zustand/middleware";

export type SidebarView = "browser" | "sources" | "docs" | "search" | "project" | "agents";
export type BottomTab = "problems" | "output" | "references";
export type Region = "left" | "right" | "bottom";
export type Theme = "light" | "dark";

type Layout = {
  left: boolean;
  right: boolean;
  bottom: boolean;
  sidebar: SidebarView;
  bottomTab: BottomTab;
  /** Unset follows the system. */
  theme: Theme | undefined;
  /** The Sources view shows every package by folder rather than the packs and mods. */
  sourceFiles: boolean;
  setOpen: (region: Region, open: boolean) => void;
  toggle: (region: Region) => void;
  /** Shows a sidebar view; picking the one already shown closes the sidebar. */
  showSidebar: (view: SidebarView) => void;
  setBottomTab: (tab: BottomTab) => void;
  setTheme: (theme: Theme) => void;
  setSourceFiles: (files: boolean) => void;
};

export const useLayout = create<Layout>()(
  persist(
    (set, get) => ({
      left: true,
      right: true,
      bottom: true,
      sidebar: "browser",
      bottomTab: "output",
      theme: undefined,
      sourceFiles: false,
      setOpen: (region, open) => set({ [region]: open }),
      toggle: (region) => set({ [region]: !get()[region] }),
      showSidebar: (view) =>
        set(get().left && get().sidebar === view ? { left: false } : { left: true, sidebar: view }),
      setBottomTab: (bottomTab) => set({ bottomTab, bottom: true }),
      setTheme: (theme) => set({ theme }),
      setSourceFiles: (sourceFiles) => set({ sourceFiles }),
    }),
    { name: "plumbed-layout", version: 1 },
  ),
);

/** The theme in effect: the chosen one, or the system's. */
export function effectiveTheme(theme: Theme | undefined): Theme {
  if (theme) return theme;
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}
