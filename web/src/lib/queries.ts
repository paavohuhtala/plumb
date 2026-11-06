// Hooks over the daemon's API: every request goes through one. Query keys start with what is asked for and then
// its key URI, so the same request from two components is fetched once. Requests with game text carry the language
// it is shown in, and wait until that is known. Annotation edits are in annotations.ts.
import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { ApiFailure, get, getBytes, post } from "../client";
import type { CallTree } from "../api/CallTree";
import type { Category } from "../api/Category";
import type { ColourOptions } from "../api/ColourOptions";
import type { Conflicts } from "../api/Conflicts";
import type { Entry } from "../api/Entry";
import type { Graph } from "../api/Graph";
import type { History } from "../api/History";
import type { LibraryEntity } from "../api/LibraryEntity";
import type { LuaApi } from "../api/LuaApi";
import type { Material } from "../api/Material";
import type { ModDetail } from "../api/ModDetail";
import type { Mods } from "../api/Mods";
import type { Object as GameObject } from "../api/Object";
import type { OpenFile } from "../api/OpenFile";
import type { ObjectSummary } from "../api/ObjectSummary";
import type { OverrideStack } from "../api/OverrideStack";
import type { Pack } from "../api/Pack";
import type { Package } from "../api/Package";
import type { Page } from "../api/Page";
import type { References } from "../api/References";
import type { ResourceText } from "../api/ResourceText";
import type { SearchHit } from "../api/SearchHit";
import type { Source } from "../api/Source";
import type { Status } from "../api/Status";
import type { Texture } from "../api/Texture";
import type { Tree } from "../api/Tree";
import { useLang } from "./language";
import { treeRef } from "./tree";

export const useStatus = () => useQuery({ queryKey: ["status"], queryFn: () => get<Status>("status") });

export function useObject(uri: string, enabled = true) {
  const lang = useLang();
  return useQuery({
    queryKey: ["object", uri, lang],
    queryFn: () => get<GameObject>("object", { key: uri, lang }),
    enabled: enabled && !!lang,
  });
}

/** A tree, by its key or URI. An owner in the URI resolves the calls that depend on the running object. */
export function useTree(uri: string, enabled = true) {
  const lang = useLang();
  const { key, owner } = treeRef(uri);
  return useQuery({
    queryKey: ["tree", key, owner, lang],
    queryFn: () => get<Tree>("tree", { key, owner: owner ?? undefined, lang }),
    enabled: enabled && !!lang,
  });
}

/** The syntaxes a tree's code can be read in: Sima, `.sasm` with what the game reads, or every byte. */
export type Syntax = "sima" | "sasm" | "sasm_exact";

/** A tree's code in `syntax`, for the object in group `owner` or, without one, for all its users. Tree and symbol
 *  names are English whatever the game language. `copy` reads the copy with that content hash, not the one in use. */
export function useSource(
  key: string,
  syntax: Syntax,
  owner: string | null,
  enabled = true,
  copy: string | null = null,
) {
  return useQuery({
    queryKey: ["source", key, owner, syntax, copy],
    queryFn: () => get<Source>("source", { key, syntax, owner: owner ?? undefined, copy: copy ?? undefined }),
    enabled,
  });
}

/** A resource's text form (TOML, .sasm), of the copy in use or of the copy with content hash `copy`. */
export const useRead = (key: string, copy: string | null = null, enabled = true) =>
  useQuery({
    queryKey: ["read", key, copy],
    queryFn: () => get<ResourceText>("read", { key, copy: copy ?? undefined }),
    enabled,
  });

/** A resource's decompressed bytes, of the copy in use or of the copy with content hash `copy`. */
export const useBytes = (key: string, copy: string | null = null, enabled = true) =>
  useQuery({
    queryKey: ["bytes", key, copy],
    queryFn: () => getBytes("bytes", { key, copy: copy ?? undefined }),
    enabled,
    staleTime: Infinity,
  });

/** A texture's size, pixel format and mip levels. */
export const useTexture = (key: string, copy: string | null = null, enabled = true) =>
  useQuery({
    queryKey: ["texture", key, copy],
    queryFn: () => get<Texture>("texture", { key, copy: copy ?? undefined }),
    enabled,
    staleTime: Infinity,
  });

/** The game's own thumbnail of an object (OBJD key) as PNG bytes with its alpha, or null. Most objects have none, so the 404 is
 *  an answer to keep: as an error it would be fetched again on every mount. */
export const useThumbnail = (key: string) =>
  useQuery({
    queryKey: ["thumbnail", key],
    queryFn: () =>
      getBytes("thumbnail", { key }).catch((e: unknown) => {
        if (e instanceof ApiFailure && e.status === 404) return null;
        throw e;
      }),
    staleTime: Infinity,
    gcTime: 10 * 60 * 1000,
    retry: false,
  });

/** An object's colour options, by its OBJD key: the swatches its MMATs offer, the default first. */
export const useColours = (key: string) =>
  useQuery({ queryKey: ["colours", key], queryFn: () => get<ColourOptions>("colours", { key }), staleTime: Infinity });

/** A material definition (TXMT): its shader family, properties and the textures it samples. */
export const useMaterial = (key: string, copy: string | null = null) =>
  useQuery({
    queryKey: ["material", key, copy],
    queryFn: () => get<Material>("material", { key, copy: copy ?? undefined }),
    staleTime: Infinity,
  });

/** A texture's mip level `mip` as PNG bytes; the daemon doesn't keep them, so they are kept here. */
export const useImage = (key: string, copy: string | null, mip: number, enabled = true) =>
  useQuery({
    queryKey: ["image", key, copy, mip],
    queryFn: () => getBytes("image", { key, copy: copy ?? undefined, mip }),
    enabled,
    staleTime: Infinity,
  });

/** A tree's control flow as basic blocks, of the copy in use or of the copy with content hash `copy`. The owner
 *  decides which calls can return false. */
export const useGraph = (key: string, owner: string | null, copy: string | null = null) =>
  useQuery({
    queryKey: ["graph", key, owner, copy],
    queryFn: () => get<Graph>("graph", { key, owner: owner ?? undefined, copy: copy ?? undefined }),
  });

/** A tree's callers or callees to `depth`; `owner` resolves callees that depend on the running object. */
export function useCalls(direction: "callers" | "callees", key: string, owner: string | null, depth: number) {
  const lang = useLang();
  const by = direction === "callees" ? owner : null;
  return useQuery({
    queryKey: [direction, key, by, depth, lang],
    queryFn: () => get<CallTree>(direction, { key, owner: by ?? undefined, depth, lang }),
    enabled: !!lang,
  });
}

/** The installed mods in load order, with what each adds, overrides and shares. The first call after an index
 *  update scans every package, so it takes a few seconds. */
export const useMods = () => useQuery({ queryKey: ["mods"], queryFn: () => get<Mods>("mods") });

/** The keys two or more mods carry, those whose copies differ first. */
export const useConflicts = (enabled = true) =>
  useQuery({ queryKey: ["conflicts"], queryFn: () => get<Conflicts>("conflicts", { limit: 2000 }), enabled });

/** What one mod package does with each of its keys. */
export const useModDetail = (path: string, enabled = true) =>
  useQuery({
    queryKey: ["mods", path],
    queryFn: () => get<ModDetail>("mods/package", { path, limit: 500 }),
    enabled,
  });

/** What a resource refers to and what refers to it. */
export const useReferences = (key: string | null) =>
  useQuery({
    queryKey: ["references", key],
    queryFn: () => get<References>("references", { key: key!, limit: 500 }),
    enabled: !!key,
  });

/** The game's Lua API. It is the executable's, so it doesn't change while the daemon runs. */
export const useLua = () =>
  useQuery({ queryKey: ["lua"], queryFn: () => get<LuaApi>("lua"), staleTime: Infinity, gcTime: Infinity });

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
export const useCatalog = (enabled = true) =>
  useQuery({ queryKey: ["catalog"], queryFn: () => get<Category[]>("catalog"), enabled });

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
/** The packs of the game, then user content, with how many packages each has. */
export const usePacks = () => useQuery({ queryKey: ["packs"], queryFn: () => get<Pack[]>("packs") });

/** Every resource in the package at `path`. */
export const useEntries = (path: string) =>
  useQuery({
    queryKey: ["entries", path],
    queryFn: () => get<Page<Entry>>("entries", { package: path, limit: 100000 }),
  });

/** Every loaded copy of a key, the one in use first; with `fields`, how each differs from the next by field. */
export const useOverrides = (key: string, fields = false) =>
  useQuery({
    queryKey: ["overrides", key, fields],
    queryFn: () => get<OverrideStack>("overrides", { key, fields }),
  });

/** The earlier copies of a key the packs keep, with how each differs by field. */
export const useHistory = (key: string) =>
  useQuery({ queryKey: ["history", key], queryFn: () => get<History>("history", { key, fields: true }) });

export const usePackages = () =>
  useQuery({ queryKey: ["packages"], queryFn: () => get<Page<Package>>("packages", { limit: 10000 }) });

/** Opens a file in the user's editor, at `line` if given. */
export const useOpenFile = () =>
  useMutation({ mutationFn: (file: OpenFile) => post<void>("open", file satisfies OpenFile) });
