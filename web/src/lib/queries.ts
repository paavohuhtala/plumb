// Query hooks over the daemon's API. Keys start with what is asked for and then its key URI, so the same request
// from two components is fetched once. Requests with game text carry the language it is shown in, and wait until
// that is known.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { get } from "../client";
import type { Category } from "../api/Category";
import type { LibraryEntity } from "../api/LibraryEntity";
import type { Object as GameObject } from "../api/Object";
import type { ObjectSummary } from "../api/ObjectSummary";
import type { Package } from "../api/Package";
import type { Page } from "../api/Page";
import type { SearchHit } from "../api/SearchHit";
import type { Status } from "../api/Status";
import type { Tree } from "../api/Tree";
import { useLang } from "./language";

export const useStatus = () => useQuery({ queryKey: ["status"], queryFn: () => get<Status>("status") });

export function useObject(uri: string, enabled = true) {
  const lang = useLang();
  return useQuery({
    queryKey: ["object", uri, lang],
    queryFn: () => get<GameObject>("object", { key: uri, lang }),
    enabled: enabled && !!lang,
  });
}

export function useTree(uri: string, enabled = true) {
  const lang = useLang();
  return useQuery({
    queryKey: ["tree", uri, lang],
    queryFn: () => get<Tree>("tree", { key: uri, lang }),
    enabled: enabled && !!lang,
  });
}

/** A semi-global library and its trees, by its group. */
export function useLibrary(group: string, enabled = true) {
  const lang = useLang();
  return useQuery({
    queryKey: ["library", group, lang],
    queryFn: () => get<LibraryEntity>("library", { key: `plumb:library/${group}`, lang }),
    enabled: enabled && !!lang,
  });
}

/** Names and strings matching `text`; the previous results stay while the next ones load. */
export function useSearch(text: string) {
  const lang = useLang();
  return useQuery({
    queryKey: ["search", text, lang],
    queryFn: () => get<SearchHit[]>("search", { text, limit: 40, lang }),
    enabled: text !== "" && !!lang,
    placeholderData: keepPreviousData,
  });
}

/** The catalog's category tree with counts. */
export const useCatalog = () => useQuery({ queryKey: ["catalog"], queryFn: () => get<Category[]>("catalog") });

/** Every object under a category, in one page: lists are sorted and filtered here. */
export function useObjects(category: string) {
  const lang = useLang();
  return useQuery({
    queryKey: ["objects", category, lang],
    queryFn: () => get<Page<ObjectSummary>>("objects", { category, limit: 10000, lang }),
    enabled: !!lang,
  });
}

/** Every package of the install and the user folder. */
export const usePackages = () =>
  useQuery({ queryKey: ["packages"], queryFn: () => get<Page<Package>>("packages", { limit: 10000 }) });
