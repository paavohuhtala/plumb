// Hooks over the daemon's API: every request goes through one. Query keys start with what is asked for and then
// its key URI, so the same request from two components is fetched once. Requests with game text carry the language
// it is shown in, and wait until that is known. Annotation edits are in annotations.ts.
import type { Syntax } from "../api/Syntax";
import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ApiFailure, getBytes } from "../client";
import type { OpenFile } from "../api/OpenFile";
import type { TypeSummary } from "../api/TypeSummary";
import { ENGLISH, useLanguageChoice } from "./language";
import type { Language } from "../api/Language";
import { treeRef } from "./tree";
import type { PatternKind } from "../api/PatternKind";
import { withPatterns } from "./catalog";
import { getJson, postJson } from "./endpoints";

export const useStatus = () => useQuery({ queryKey: ["status"], queryFn: () => getJson("status") });

export function useObject(uri: string, enabled = true) {
  const lang = useLang();
  return useQuery({
    queryKey: ["object", uri, lang],
    queryFn: () => getJson("object", { key: uri, lang }),
    enabled: enabled && !!lang,
  });
}

/** A tree, by its key or URI. An owner in the URI resolves the calls that depend on the running object. */
export function useTree(uri: string, enabled = true) {
  const lang = useLang();
  const { key, owner } = treeRef(uri);
  return useQuery({
    queryKey: ["tree", key, owner, lang],
    queryFn: () => getJson("tree", { key, owner: owner ?? undefined, lang }),
    enabled: enabled && !!lang,
  });
}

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
    queryFn: () => getJson("source", { key, syntax, owner: owner ?? undefined, copy: copy ?? undefined }),
    enabled,
  });
}

/** A resource's text form (TOML, .sasm), of the copy in use or of the copy with content hash `copy`. */
export const useRead = (key: string, copy: string | null = null, enabled = true) =>
  useQuery({
    queryKey: ["read", key, copy],
    queryFn: () => getJson("read", { key, copy: copy ?? undefined }),
    enabled,
  });

/** Two copies of a resource compared as bytes, for those without a text form: where and how much they differ. A side
 *  is a key and the content hash of the copy, none for the copy in use. */
export const useBytesDiff = (a: [string, string | null], b: [string, string | null], enabled = true) =>
  useQuery({
    queryKey: ["compare-bytes", a, b],
    queryFn: () => getJson("compare/bytes", { a: a[0], a_copy: a[1] ?? undefined, b: b[0], b_copy: b[1] ?? undefined }),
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
    queryFn: () => getJson("texture", { key, copy: copy ?? undefined }),
    enabled,
    staleTime: Infinity,
  });

/** The game's own thumbnail of an object (OBJD key) as PNG bytes with its alpha, or null. Most objects have none, so the 404 is
 *  an answer to keep: as an error it would be fetched again on every mount. */
export const useThumbnail = (key: string, enabled = true) =>
  useQuery({
    queryKey: ["thumbnail", key],
    enabled,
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
  useQuery({ queryKey: ["colours", key], queryFn: () => getJson("colours", { key }), staleTime: Infinity });

/** An object's model as binary glTF, in game space with the game's material state in each material's extras; `colour`
 *  is a swatch's family from the object's colour options. Kept only while a viewer is open. */
export const useModel = (key: string, colour: string | undefined, enabled = true) =>
  useQuery({
    queryKey: ["model", key, colour ?? null],
    queryFn: () => getBytes("model", { key, colour }),
    enabled,
    staleTime: Infinity,
    gcTime: 60 * 1000,
    retry: false,
  });

/** A material definition (TXMT): its shader family, properties and the textures it samples. */
export const useMaterial = (key: string, copy: string | null = null) =>
  useQuery({
    queryKey: ["material", key, copy],
    queryFn: () => getJson("material", { key, copy: copy ?? undefined }),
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
export const useGraph = (key: string, owner: string | null, copy: string | null = null, enabled = true) =>
  useQuery({
    queryKey: ["graph", key, owner, copy],
    enabled,
    queryFn: () => getJson("graph", { key, owner: owner ?? undefined, copy: copy ?? undefined }),
  });

/** A tree's callers or callees to `depth`; `owner` resolves callees that depend on the running object. */
export function useCalls(direction: "callers" | "callees", key: string, owner: string | null, depth: number) {
  const lang = useLang();
  const by = direction === "callees" ? owner : null;
  return useQuery({
    queryKey: [direction, key, by, depth, lang],
    queryFn: () => getJson(direction, { key, owner: by ?? undefined, depth, lang }),
    enabled: !!lang,
  });
}

const summaryMaps = new WeakMap<TypeSummary[], Map<string, string>>();

/** The summaries by type name, built once for each answer. */
function summariesByName(list: TypeSummary[]): Map<string, string> {
  let map = summaryMaps.get(list);
  if (!map) summaryMaps.set(list, (map = new Map(list.map((t) => [t.type_name, t.summary]))));
  return map;
}

/** What a resource type is, in plain words, if the daemon knows. The list is fixed while it runs, so it is read once;
 *  until it arrives, or where the daemon has none, there is no summary. */
export const useTypeSummary = (name: string): string | undefined =>
  useQuery({
    queryKey: ["type-summaries"],
    queryFn: () => getJson("type-summaries"),
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
    select: (list) => summariesByName(list).get(name),
  }).data;

/** The installed mods in load order, with what each adds, overrides and shares. The first call after an index
 *  update scans every package, so it takes a few seconds. */
export const useMods = () => useQuery({ queryKey: ["mods"], queryFn: () => getJson("mods") });

/** The game packages that aren't Maxis's, grouped by known mod and by what they are. */
export const useGameMods = () => useQuery({ queryKey: ["game-mods"], queryFn: () => getJson("game-mods") });

/** The conflicts between mods, grouped by the mods involved, and how many harmless duplicates there are. */
export const useConflictGroups = (enabled = true) =>
  useQuery({ queryKey: ["conflict-groups"], queryFn: () => getJson("conflicts/groups"), enabled });

/** Duplicates are fetched this many at a time, as they are asked for. */
const DUPLICATES_PAGE = 200;

/** The resources every mod's copy of which is identical, a page at a time. */
export const useDuplicates = (enabled: boolean) =>
  useInfiniteQuery({
    queryKey: ["conflict-duplicates"],
    initialPageParam: 0,
    queryFn: ({ pageParam }) => getJson("conflicts/duplicates", { offset: pageParam, limit: DUPLICATES_PAGE }),
    getNextPageParam: (last, pages) => {
      const read = pages.reduce((n, p) => n + p.items.length, 0);
      return read < last.total ? read : undefined;
    },
    enabled,
  });

/** What one mod package does with each of its keys. */
export const useModDetail = (path: string, enabled = true) =>
  useQuery({
    queryKey: ["mods", path],
    queryFn: () => getJson("mods/package", { path, limit: 500 }),
    enabled,
  });

/** What a resource refers to and what refers to it. */
export const useReferences = (key: string | null) =>
  useQuery({
    queryKey: ["references", key],
    queryFn: () => getJson("references", { key: key!, limit: 500 }),
    enabled: !!key,
  });

/** The game's Lua API. It is the executable's, so it doesn't change while the daemon runs. */
export const useLua = () =>
  useQuery({ queryKey: ["lua"], queryFn: () => getJson("lua"), staleTime: Infinity, gcTime: Infinity });

/** A semi-global library and its trees, by its group. */
export function useLibrary(group: string, enabled = true) {
  const lang = useLang();
  return useQuery({
    queryKey: ["library", group, lang],
    queryFn: () => getJson("library", { key: `plumb:library/${group}`, lang }),
    enabled: enabled && !!lang,
  });
}

/** How many hits the palette asks for; a search that fills it may have more. */
export const SEARCH_LIMIT = 40;

/** Names and strings matching `text`; the previous results stay while the next ones load. */
export function useSearch(text: string) {
  const lang = useLang();
  return useQuery({
    queryKey: ["search", text, lang],
    queryFn: () => getJson("search", { text, limit: SEARCH_LIMIT, lang }),
    enabled: text !== "" && !!lang,
    placeholderData: keepPreviousData,
  });
}

/** Every floor or wall pattern, the hidden ones too: lists are sorted and filtered here. */
const patternsQuery = (kind: PatternKind) => ({
  queryKey: ["patterns", kind],
  queryFn: () => getJson("patterns", { kind, hidden: true, limit: 10000 }),
});

/** The catalog's category tree with counts, and the floors and walls, by subsort, under Build mode. */
export function useCatalog(enabled = true) {
  const client = useQueryClient();
  return useQuery({
    queryKey: ["catalog"],
    queryFn: async () => {
      const [roots, floors, walls] = await Promise.all([
        getJson("catalog"),
        client.ensureQueryData(patternsQuery("floor")),
        client.ensureQueryData(patternsQuery("wall")),
      ]);
      return withPatterns(roots, { floor: floors.items, wall: walls.items });
    },
    enabled,
  });
}

export const usePatterns = (kind: PatternKind) => useQuery(patternsQuery(kind));

/** The game's seed thumbnail of a pattern (`plumb:pattern/...`) as PNG or JPEG bytes. */
export const usePatternThumbnail = (uri: string, enabled = true) =>
  useQuery({
    queryKey: ["pattern-thumbnail", uri],
    enabled,
    queryFn: () => getBytes("pattern/thumbnail", { uri }),
    staleTime: Infinity,
    gcTime: 10 * 60 * 1000,
    retry: false,
  });

/** An XOBJ catalog record as a table, with the floor or wall pattern it defines. */
export const useRecord = (key: string, copy: string | null = null) =>
  useQuery({
    queryKey: ["record", key, copy],
    queryFn: () => getJson("record", { key, copy: copy ?? undefined }),
  });

/** Every object under a category, in one page: lists are sorted and filtered here. */
export function useObjects(category: string) {
  const lang = useLang();
  return useQuery({
    queryKey: ["objects", category, lang],
    queryFn: () => getJson("objects", { category, limit: 10000, lang }),
    enabled: !!lang,
  });
}

/** Every package of the install and the user folder. */
/** The packs of the game, then user content, with how many packages each has. */
export const usePacks = () => useQuery({ queryKey: ["packs"], queryFn: () => getJson("packs") });

/** Every resource in the package at `path`. */
export const useEntries = (path: string) =>
  useQuery({
    queryKey: ["entries", path],
    queryFn: () => getJson("entries", { package: path, limit: 100000 }),
  });

/** Every loaded copy of a key, the one in use first; with `fields`, how each differs from the next by field. */
export const useOverrides = (key: string, fields = false) =>
  useQuery({
    queryKey: ["overrides", key, fields],
    queryFn: () => getJson("overrides", { key, fields }),
  });

/** The earlier copies of a key the packs keep, with how each differs by field. */
export const useHistory = (key: string) =>
  useQuery({ queryKey: ["history", key], queryFn: () => getJson("history", { key, fields: true }) });

export const usePackages = () =>
  useQuery({ queryKey: ["packages"], queryFn: () => getJson("packages", { limit: 10000 }) });

/** Opens a file in the user's editor, at `line` if given. */
export const useOpenFile = () => useMutation({ mutationFn: (file: OpenFile) => postJson("open", file) });

/** The languages the install has, and the game's own. */
export const useLanguages = () =>
  useQuery({ queryKey: ["languages"], queryFn: () => getJson("languages"), staleTime: Infinity });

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
