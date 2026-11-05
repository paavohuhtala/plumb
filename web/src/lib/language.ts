// The language game text is shown in: catalog names and descriptions, pie menus and tree labels. Kept across
// reloads; until one is picked it is the game's own.
import { useQuery } from "@tanstack/react-query";
import { create } from "zustand";
import { persist } from "zustand/middleware";
import { get } from "../client";
import type { Language } from "../api/Language";
import type { Languages } from "../api/Languages";

export const ENGLISH = "en-us";

export const useLanguageChoice = create<{ chosen: string | undefined }>()(
  persist(() => ({ chosen: undefined as string | undefined }), { name: "plumbed-language", version: 1 }),
);

export const setLanguage = (code: string) => useLanguageChoice.setState({ chosen: code });

export const useLanguages = () =>
  useQuery({ queryKey: ["languages"], queryFn: () => get<Languages>("languages"), staleTime: Infinity });

/** The code of the language in effect: the one picked if the install has it, else the game's, else English;
 *  undefined until the install's languages are known. */
export function useLang(): string | undefined {
  const chosen = useLanguageChoice((s) => s.chosen);
  const languages = useLanguages();
  const all = languages.data;
  if (!all) return languages.isError ? (chosen ?? ENGLISH) : undefined;
  if (chosen && all.languages.some((l) => l.code === chosen)) return chosen;
  return all.game ?? ENGLISH;
}

/** The language in effect and the other languages, the game's and English first. */
export function useLanguageMenu(): { current: Language | undefined; languages: Language[]; game: string | null } {
  const lang = useLang();
  const all = useLanguages().data;
  const game = all?.game ?? null;
  const rank = (l: Language) => (l.code === game ? 0 : l.code === ENGLISH ? 1 : 2);
  const languages = (all?.languages ?? []).toSorted((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
  return { current: languages.find((l) => l.code === lang), languages, game };
}
