// The language game text is shown in: catalog names and descriptions, pie menus and tree labels. Kept across
// reloads; until one is picked it is the game's own. The languages the install has, and the one in effect, are in
// queries.ts.
import { create } from "zustand";
import { persist } from "zustand/middleware";

export const ENGLISH = "en-us";

export const useLanguageChoice = create<{ chosen: string | undefined }>()(
  persist(() => ({ chosen: undefined as string | undefined }), { name: "plumbed-language", version: 1 }),
);

export const setLanguage = (code: string) => useLanguageChoice.setState({ chosen: code });
