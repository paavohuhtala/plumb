// Query hooks over the daemon's API. Keys start with what is asked for and then its key URI, so the same request
// from two components is fetched once.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { get } from "../client";
import type { Object as GameObject } from "../api/Object";
import type { SearchHit } from "../api/SearchHit";
import type { Status } from "../api/Status";
import type { Tree } from "../api/Tree";

export const useStatus = () => useQuery({ queryKey: ["status"], queryFn: () => get<Status>("status") });

export const useObject = (uri: string, enabled = true) =>
  useQuery({ queryKey: ["object", uri], queryFn: () => get<GameObject>("object", { key: uri }), enabled });

export const useTree = (uri: string, enabled = true) =>
  useQuery({ queryKey: ["tree", uri], queryFn: () => get<Tree>("tree", { key: uri }), enabled });

/** Names and strings matching `text`; the previous results stay while the next ones load. */
export const useSearch = (text: string) =>
  useQuery({
    queryKey: ["search", text],
    queryFn: () => get<SearchHit[]>("search", { text, limit: 40 }),
    enabled: text !== "",
    placeholderData: keepPreviousData,
  });
