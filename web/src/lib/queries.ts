// Query hooks over the daemon's API. Keys start with what is asked for and then its key URI, so the same request
// from two components is fetched once.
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

export const useStatus = () => useQuery({ queryKey: ["status"], queryFn: () => get<Status>("status") });

export const useObject = (uri: string, enabled = true) =>
  useQuery({ queryKey: ["object", uri], queryFn: () => get<GameObject>("object", { key: uri }), enabled });

export const useTree = (uri: string, enabled = true) =>
  useQuery({ queryKey: ["tree", uri], queryFn: () => get<Tree>("tree", { key: uri }), enabled });

/** A semi-global library and its trees, by its group. */
export const useLibrary = (group: string, enabled = true) =>
  useQuery({
    queryKey: ["library", group],
    queryFn: () => get<LibraryEntity>("library", { key: `plumb:library/${group}` }),
    enabled,
  });

/** Names and strings matching `text`; the previous results stay while the next ones load. */
export const useSearch = (text: string) =>
  useQuery({
    queryKey: ["search", text],
    queryFn: () => get<SearchHit[]>("search", { text, limit: 40 }),
    enabled: text !== "",
    placeholderData: keepPreviousData,
  });

/** The catalog's category tree with counts. */
export const useCatalog = () => useQuery({ queryKey: ["catalog"], queryFn: () => get<Category[]>("catalog") });

/** Every object under a category, in one page: lists are sorted and filtered here. */
export const useObjects = (category: string) =>
  useQuery({
    queryKey: ["objects", category],
    queryFn: () => get<Page<ObjectSummary>>("objects", { category, limit: 10000 }),
  });

/** Every package of the install and the user folder. */
export const usePackages = () =>
  useQuery({ queryKey: ["packages"], queryFn: () => get<Page<Package>>("packages", { limit: 10000 }) });
