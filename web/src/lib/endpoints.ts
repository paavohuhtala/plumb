// What each of the daemon's JSON endpoints answers, by its path under /api/. The query hooks fetch through it and
// the end-to-end tests' mock daemon is checked against it, so the two can't drift apart.
import type { CallTree } from "../api/CallTree";
import type { BytesDiff } from "../api/BytesDiff";
import type { CatalogRecord } from "../api/CatalogRecord";
import type { Category } from "../api/Category";
import type { ColourOptions } from "../api/ColourOptions";
import type { ConflictGroups } from "../api/ConflictGroups";
import type { ConflictPage } from "../api/ConflictPage";
import type { Entry } from "../api/Entry";
import type { GameMods } from "../api/GameMods";
import type { Graph } from "../api/Graph";
import type { History } from "../api/History";
import type { Languages } from "../api/Languages";
import type { LibraryEntity } from "../api/LibraryEntity";
import type { LuaApi } from "../api/LuaApi";
import type { Material } from "../api/Material";
import type { ModDetail } from "../api/ModDetail";
import type { Mods } from "../api/Mods";
import type { Object as GameObject } from "../api/Object";
import type { ObjectSummary } from "../api/ObjectSummary";
import type { OverrideStack } from "../api/OverrideStack";
import type { Pack } from "../api/Pack";
import type { Package } from "../api/Package";
import type { PatternSummary } from "../api/PatternSummary";
import type { Page } from "../api/Page";
import type { References } from "../api/References";
import type { ResourceText } from "../api/ResourceText";
import type { SearchHit } from "../api/SearchHit";
import type { SearchPage } from "../api/SearchPage";
import type { Source } from "../api/Source";
import type { Status } from "../api/Status";
import type { Texture } from "../api/Texture";
import type { Tree } from "../api/Tree";
import type { TypeSummary } from "../api/TypeSummary";
import { get, post } from "../client";
import type { Annotate } from "../api/Annotate";
import type { Annotated } from "../api/Annotated";
import type { OpenFile } from "../api/OpenFile";

export type Endpoints = {
  status: Status;
  packs: Pack[];
  packages: Page<Package>;
  entries: Page<Entry>;
  catalog: Category[];
  objects: Page<ObjectSummary>;
  patterns: Page<PatternSummary>;
  record: CatalogRecord;
  object: GameObject;
  library: LibraryEntity;
  tree: Tree;
  source: Source;
  read: ResourceText;
  graph: Graph;
  callers: CallTree;
  callees: CallTree;
  overrides: OverrideStack;
  history: History;
  references: References;
  texture: Texture;
  material: Material;
  colours: ColourOptions;
  mods: Mods;
  "mods/package": ModDetail;
  "compare/bytes": BytesDiff;
  "type-summaries": TypeSummary[];
  "conflicts/groups": ConflictGroups;
  "conflicts/duplicates": ConflictPage;
  "game-mods": GameMods;
  search: SearchHit[];
  "search/page": SearchPage;
  lua: LuaApi;
  languages: Languages;
};

/** The JSON answer of endpoint `path`. */
export const getJson = <K extends keyof Endpoints>(
  path: K,
  params?: Record<string, string | number | boolean | undefined>,
) => get<Endpoints[K]>(path, params);

/** What each of the daemon's POST operations takes and answers; an operation with no body in its answer gives void. */
export type Posts = {
  annotate: { body: Annotate; answer: Annotated };
  open: { body: OpenFile; answer: void };
};

/** The answer of operation `path`, sent `body`. */
export const postJson = <K extends keyof Posts>(path: K, body: Posts[K]["body"]) =>
  post<Posts[K]["answer"]>(path, body);
