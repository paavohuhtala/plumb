// A mocked daemon: every /api route answers from fixtures, and the event websocket says hello.
import type { Endpoints } from "../src/lib/endpoints";
import { testGlb } from "./glb";
import type { Page } from "@playwright/test";
import type { CallTree } from "../src/api/CallTree";
import type { Annotate } from "../src/api/Annotate";
import type { BytesDiff } from "../src/api/BytesDiff";
import type { CatalogRecord } from "../src/api/CatalogRecord";
import type { Category } from "../src/api/Category";
import type { ColourOptions } from "../src/api/ColourOptions";
import type { Entry } from "../src/api/Entry";
import type { Conflict } from "../src/api/Conflict";
import type { ConflictGroups } from "../src/api/ConflictGroups";
import type { GameMods } from "../src/api/GameMods";
import type { Graph } from "../src/api/Graph";
import type { Languages } from "../src/api/Languages";
import type { LibraryEntity } from "../src/api/LibraryEntity";
import type { LuaApi } from "../src/api/LuaApi";
import type { LuaFunction } from "../src/api/LuaFunction";
import type { Material } from "../src/api/Material";
import type { ModDetail } from "../src/api/ModDetail";
import type { ModKey } from "../src/api/ModKey";
import type { Mods } from "../src/api/Mods";
import type { Object as GameObject } from "../src/api/Object";
import type { ObjectSummary } from "../src/api/ObjectSummary";
import type { OpenFile } from "../src/api/OpenFile";
import type { OverrideStack } from "../src/api/OverrideStack";
import type { Package } from "../src/api/Package";
import type { PatternSummary } from "../src/api/PatternSummary";
import type { Page as ApiPage } from "../src/api/Page";
import type { References } from "../src/api/References";
import type { ResourceText } from "../src/api/ResourceText";
import type { SearchHit } from "../src/api/SearchHit";
import type { SearchKind } from "../src/api/SearchKind";
import type { Source } from "../src/api/Source";
import type { SourceAnnotations } from "../src/api/SourceAnnotations";
import type { Status } from "../src/api/Status";
import type { Syntax } from "../src/api/Syntax";
import type { Texture } from "../src/api/Texture";
import type { Tree } from "../src/api/Tree";
import type { TypeSummary } from "../src/api/TypeSummary";

const GLOBALS = "7F92832C";
const TV = "7F2785FB";
const PACKAGE = "G:/TS2/SP9/TSData/Res/Objects/objects.package";

export const status: Status = {
  version: "0.1.0",
  game_dir: "G:/TS2",
  user_dir: null,
  game_index: { path: "game.db", packages: 1, entries: 26, contents: 26 },
  user_index: null,
  indexing: false,
};

const library = { group: GLOBALS, name: "TelevisionGlobals", trees: 127, users: 20 };

/** The library with 14 of its trees, two more than the Code view lists at first. */
const libraryEntity: LibraryEntity = {
  uri: `plumb:library/${GLOBALS}`,
  library,
  users: [
    { key: `plumb:OBJD/${TV}/41A9`, name: 'Trottco 27" MultiVid IV Television' },
    { key: "plumb:OBJD/7F0C4D39/41A7", name: "SoMa Wall-Eye Large Screen Flat Panel Television" },
  ],
  trees: Array.from({ length: 14 }, (_, i) => ({
    key: `plumb:BHAV/${GLOBALS}/${(0x2000 + i).toString(16).toUpperCase()}`,
    name: `Television - Tree ${i}`,
  })),
  constants: [],
  strings: [],
};

export const object: GameObject = {
  uri: "plumb:object/3738A2E9",
  key: `plumb:OBJD/${TV}/41A9`,
  definition: "Television - Floor - Moderate",
  name: 'Trottco 27" MultiVid IV Television',
  description: 'Keep yourself entertained with this 27" television from Trottco.',
  name_en: null,
  description_en: null,
  guid: 0x3738a2e9,
  price: 500,
  category: "buy/electronics/tvs-and-computers",
  ratings: [
    { need: "fun", value: 4 },
    { need: "environment", value: 1 },
  ],
  group: TV,
  layer: "game",
  pack: "SP9",
  package: PACKAGE,
  library,
  tiles: [],
  others: [],
  shadowed_by: null,
  shadows: [],
  interactions: [
    {
      index: 0,
      menu: "Watch",
      menu_en: null,
      action: { instance: 0x2010, tree: { key: `plumb:BHAV/${GLOBALS}/2010`, name: "Interaction - Watch" } },
      guard: { instance: 0x2011, tree: { key: `plumb:BHAV/${GLOBALS}/2011`, name: "Interaction - Watch - TEST" } },
      flags: ["visitor", "children", "adults", "elders", "teens"],
      who: ["adults", "children", "teens", "elders"],
      autonomy: 50,
      adverts: [{ motive: "fun", delta: 30, min: 0, groups: ["adult", "child", "teen", "elder"] }],
    },
  ],
  events: [
    {
      index: 1,
      event: "main",
      action: { instance: 0x1000, tree: { key: `plumb:BHAV/${TV}/1000`, name: "Function - Main" } },
      guard: null,
    },
  ],
  trees: [{ key: `plumb:BHAV/${TV}/1000`, name: "Function - Main" }],
  constants: [{ key: `plumb:BCON/${TV}/1001`, name: "Tuning", count: 8 }],
  strings: [{ key: `plumb:CTSS/${TV}/7D0`, name: null, count: 2 }],
  files: [
    { key: `plumb:BCON/${TV}/1001`, name: "Tuning" },
    { key: `plumb:BHAV/${TV}/1000`, name: "Function - Main" },
    { key: `plumb:CTSS/${TV}/7D0`, name: null },
    { key: `plumb:OBJD/${TV}/41A9`, name: "Television - Floor - Moderate" },
  ],
};

export const tree: Tree = {
  uri: `plumb:tree/${GLOBALS}/2010`,
  key: `plumb:BHAV/${GLOBALS}/2010`,
  name: "Interaction - Watch",
  scope: "semiglobal",
  objects: [],
  library,
  args: 0,
  locals: 2,
  nodes: 12,
  param_names: [],
  local_names: ["channel", "timer"],
  layer: "game",
  pack: "SP9",
  package: PACKAGE,
  copies: 1,
  callers: [],
  runs: [{ key: `plumb:TTAB/${TV}/80`, via: "action", site: 0, label: "Watch" }],
  more: 0,
  callees: [
    {
      scope: "global",
      instance: 0x118,
      tree: { key: "plumb:BHAV/7FD46CD0/118", name: "Idle" },
      depends_on_object: false,
    },
  ],
};

const callers: CallTree = {
  key: tree.key,
  name: tree.name,
  direction: "callers",
  nodes: [{ depth: 1, key: `plumb:TTAB/${TV}/80`, name: null, via: "action", label: "Watch", repeat: false, more: 0 }],
  more: 0,
  truncated: false,
};

const callees: CallTree = {
  key: tree.key,
  name: tree.name,
  direction: "callees",
  nodes: [
    { depth: 1, key: "plumb:BHAV/7FD46CD0/118", name: "Idle", via: "call", label: null, repeat: false, more: 0 },
    {
      depth: 1,
      key: null,
      name: null,
      via: "call",
      label: "private 0x1001 of the running object",
      repeat: false,
      more: 0,
    },
  ],
  more: 0,
  truncated: false,
};

const text: ResourceText = {
  key: tree.key,
  path: "semiglobals/televisionglobals/bhav/2010 interaction-watch.sasm",
  form: "sasm",
  text: 'bhav 0x2010 "Interaction - Watch" {\n    call global 0x0118 () -> true\n}\n',
  note: null,
  size: 64,
  layer: "game",
  package: PACKAGE,
};

/** The tree decompiled for all users of its library. Tokens and the node map are empty, as the daemon serves them
 *  until the printers emit them. */
const source: Source = {
  key: tree.key,
  syntax: "sima",
  origin: "decompiled",
  path: null,
  owner: null,
  partial: null,
  text: '#[bhav(0x2010, name = "Interaction - Watch", locals = 2)]\nfn interaction_watch() -> bool {\n    bhav(0x1001)()\n    idle()\n}\n',
  tokens: [],
  map: [],
  diagnostics: [
    {
      severity: "info",
      code: "divergent_call",
      message: "The users' trees at 0x1001 differ.",
      range: null,
      nodes: [0],
    },
  ],
  version: "0000000000000001",
  annotations: null,
  declarations: [],
};

const at = (line: number, from: number, to: number) => ({
  start: { line, column: from },
  end: { line, column: to },
});

/** The address of the tree's first local, as the printer names it. */
export const LOCAL = `plumb:tree/${GLOBALS}/2010#local[0]@n2`;

/** The tree for the television, with tokens and a node map: its private call has a name, `idle` links to its
 *  tree, and its local can be annotated. */
const ownSource: Source = {
  ...source,
  owner: TV,
  text: '#[bhav(0x2010, name = "Interaction - Watch", locals = 2)]\nfn interaction_watch() -> bool {\n    find_channel()\n    idle()\n    local[0] = 5\n}\n',
  tokens: [
    { range: at(1, 0, 2), kind: "keyword", target: null, value: null },
    { range: at(2, 4, 16), kind: "call", target: `plumb:tree/${TV}/1001`, value: null },
    { range: at(3, 4, 8), kind: "call", target: "plumb:tree/7FD46CD0/118", value: null },
    { range: at(4, 4, 12), kind: "name", target: LOCAL, value: null },
  ],
  map: [
    { node: 0, ranges: [at(2, 4, 18)] },
    { node: 1, ranges: [at(3, 4, 10)] },
    { node: 2, ranges: [at(4, 4, 16)] },
  ],
  diagnostics: [
    {
      severity: "info",
      code: "copied_tail",
      message: "One node is printed in more than one place.",
      range: null,
      nodes: [1],
    },
  ],
  version: "0000000000000002",
};

/** The tree's source in `syntax` for `owner`: Sima for all users or for the television, or its .sasm. */
/** The tree's .sasm: what the game reads, or every byte. One node a line, as the daemon maps it. */
const SASM = [
  'bhav 0x2010 "Interaction - Watch" {',
  '    call private "Find Channel" ()      -> n1 else false',
  "n1:",
  '    call global "Idle" () -> true',
  "}",
];

/** The copy of the tree beneath the one in use, in the base game: its private call returns true where it fails. */
export const OLDER = "b".repeat(32);

function sasmOf(exact: boolean, older: boolean): Pick<Source, "text" | "map"> {
  const base = older ? SASM.with(1, SASM[1].replace("else false", "else true")) : SASM;
  const lines = exact ? base.with(1, `${base[1]}  unused(b2: 0x01)`) : base;
  return {
    text: `${lines.join("\n")}\n`,
    map: [
      { node: 0, ranges: [at(1, 4, lines[1].length)] },
      { node: 1, ranges: [at(3, 4, lines[3].length)] },
    ],
  };
}

/** The tree's control flow: node 0 goes on to node 1 or leaves false; node 1 returns true. */
export const graph: Graph = {
  key: tree.key,
  nodes: [
    {
      node: 0,
      opcode: 0x02,
      runs: "expr",
      version: 0,
      true_target: { node: 1, exit: null },
      false_target: { node: null, exit: "false" },
      operands: [{ name: "expression", value: "param[0] == 0" }],
      bytes: "00000500000000000000000000000000",
    },
    {
      node: 1,
      opcode: 0x2002,
      runs: "Function - Channel Get",
      version: 0,
      true_target: { node: null, exit: "true" },
      false_target: { node: null, exit: "false" },
      operands: [{ name: "arguments", value: "(..temps)" }],
      bytes: "ffffffffffffffff0000000000000000",
    },
  ],
  blocks: [
    {
      nodes: [0],
      reachable: true,
      exits: [
        { kind: "true", block: 1, exit: null },
        { kind: "false", block: null, exit: "false" },
      ],
    },
    { nodes: [1], reachable: true, exits: [{ kind: "single", block: null, exit: "true" }] },
  ],
};

/** The graph of a copy: the older one's node 0 returns true where the one in use fails. */
const graphOf = (copy: string | null): Graph =>
  copy === OLDER
    ? {
        ...graph,
        blocks: graph.blocks.with(0, {
          ...graph.blocks[0],
          exits: [graph.blocks[0].exits[0], { kind: "false", block: null, exit: "true" }],
        }),
      }
    : graph;

function sourceOf(
  syntax: Syntax,
  owner: string | null,
  annotations: SourceAnnotations | null,
  copy: string | null,
): Source {
  if (syntax === "sima") return owner === TV ? { ...ownSource, annotations } : { ...source, owner, annotations };
  const sasm = sasmOf(syntax === "sasm_exact", copy === OLDER);
  return { ...source, syntax, origin: "disassembled", owner, partial: null, diagnostics: [], annotations, ...sasm };
}

/** Applies an annotation edit to a tree's annotations, as the daemon edits its file. */
function applyEdit(file: SourceAnnotations, { address, field, value }: Annotate) {
  if (field === "comment") {
    const node = Number(address.split("#n")[1]);
    file.comments = file.comments.filter((c) => c.node !== node);
    if (value) file.comments.push({ node, text: value });
    return;
  }
  const v = file.variables.find((x) => x.address === address) ?? { address, name: null, type: null };
  file.variables = [...file.variables.filter((x) => x.address !== address), { ...v, [field]: value }];
}

/** A mod's copy of the television's strings, over the game's. */
export const MOD = "c".repeat(32);

/** A resource's text form: the television's tuning and strings differ between their copies. */
function readOf(key: string, copy: string | null): ResourceText {
  if (key.includes("BCON/"))
    return { ...text, key, form: "toml", text: copy === OLDER ? "values = [1, 2]\n" : "values = [1, 3]\n" };
  if (key.includes("STR#/"))
    return {
      ...text,
      key,
      form: "toml",
      text: `[[strings]]\nvalue = "${copy === MOD ? "Watch Movie Now" : "Watch Movie"}"\n`,
    };
  // Materials and lighting scripts have no text form yet.
  if (key.includes("TXMT/") || key.includes("ADEE8D84/"))
    return { ...text, key, form: "raw", text: null, note: null, size: 125 };
  return { ...text, key };
}

/** What the daemon says some resource types are. */
const typeSummaries: TypeSummary[] = [
  { type_name: "STR#", type_id: 0x53545223, summary: "Text strings" },
  { type_name: "BCON", type_id: 0x42434f4e, summary: "SimAntics constants table" },
  { type_name: "TXMT", type_id: 0x49596978, summary: "Material" },
  { type_name: "ADEE8D84", type_id: 0xadee8d84, summary: "Lighting script" },
];

/** A material of 125 bytes whose copy of 138 differs in a span small enough to show. */
export const MATERIAL = "plumb:TXMT/1C0532FA/FFFFAF94/1948A2C0";
/** A lighting script whose two copies differ by thousands of bytes. */
export const LIGHTING = "plumb:ADEE8D84/7FC1A1F1/FF49A060/6359ED0C";

/** A byte of the material's first copy. */
const byteAt = (i: number) => (i * 7 + 1) % 256;

/** Bytes 32 to 96 as hex, each from `f`. */
const hex = (f: (i: number) => number) =>
  Array.from({ length: 64 }, (_, i) =>
    f(32 + i)
      .toString(16)
      .padStart(2, "0"),
  ).join("");

/** Two copies compared as bytes: the material's change has a window around it, the lighting script's is too big. */
function bytesDiff(a: string): BytesDiff {
  if (a.includes("ADEE8D84/"))
    return { a_size: 14449, b_size: 9571, from: 288, a_span: 14000, b_span: 9122, differing: 4878, window: null };
  return {
    a_size: 125,
    b_size: 138,
    from: 48,
    a_span: 20,
    b_span: 33,
    differing: 33,
    window: { offset: 32, a: hex(byteAt), b: hex((i) => (i >= 48 && i < 81 ? byteAt(i) ^ 0xff : byteAt(i))) },
  };
}

const stack = (key: string): OverrideStack => ({
  key,
  copies: [
    // The television's strings are modded.
    ...(key.includes("STR#/")
      ? [
          {
            layer: "user" as const,
            package: "C:/Mods/tv-strings.package",
            pack: "",
            rel: "Mods/tv-strings.package",
            resource: 0,
            hash: MOD,
            same_as_beneath: false,
            changes: null,
          },
        ]
      : []),
    {
      layer: "game",
      package: PACKAGE,
      pack: "SP9",
      rel: "Res/Objects/objects.package",
      resource: 0,
      hash: "0".repeat(32),
      same_as_beneath: false,
      changes: null,
    },
    // A tree and a constant table have a copy beneath them, in the base game.
    ...(key.includes("BHAV/") || key.includes("BCON/")
      ? [
          {
            layer: "game" as const,
            package: "G:/TS2/Base/TSData/Res/Objects/objects.package",
            pack: "Base",
            rel: "TSData/Res/Objects/objects.package",
            resource: 0,
            hash: OLDER,
            same_as_beneath: false,
            changes: null,
          },
        ]
      : []),
  ],
  others: 0,
});

export const catalog: Category[] = [
  {
    path: "buy",
    name: "Buy mode",
    count: 3,
    children: [
      {
        path: "buy/electronics",
        name: "Electronics",
        count: 3,
        children: [
          { path: "buy/electronics/tvs-and-computers", name: "TVs and computers", count: 2, children: [] },
          { path: "buy/electronics/audio", name: "Audio", count: 1, children: [] },
        ],
      },
    ],
  },
  { path: "build", name: "Build mode", count: 0, children: [] },
  { path: "none", name: "Not in the catalog", count: 0, children: [] },
];

export const objectList: ObjectSummary[] = [
  {
    key: object.key,
    uri: object.uri,
    name: object.name!,
    name_en: null,
    definition: object.definition,
    category: "buy/electronics/tvs-and-computers",
    price: object.price,
    pack: "Base",
    layer: "game",
    library: "TelevisionGlobals",
    ratings: [
      { need: "fun", value: 6 },
      { need: "environment", value: 2 },
    ],
  },
  {
    key: `plumb:OBJD/7F0C4D39/41A7`,
    uri: "plumb:object/0C1A39B4",
    name: "SoMa Wall-Eye Large Screen Flat Panel Television",
    name_en: null,
    definition: "Television - Floor - Expensive",
    category: "buy/electronics/tvs-and-computers",
    price: 3500,
    pack: "EP2",
    layer: "game",
    library: "TelevisionGlobals",
    ratings: [
      { need: "fun", value: 9 },
      { need: "environment", value: 3 },
    ],
  },
  {
    key: `plumb:OBJD/7F5A4C71/41A7`,
    uri: "plumb:object/5A4C7100",
    name: "Zimmerform Stereo",
    name_en: null,
    definition: "Stereo - Floor - Cheap",
    category: "buy/electronics/audio",
    price: 125,
    pack: "Base",
    layer: "game",
    library: "StereoGlobals",
    ratings: [{ need: "fun", value: 3 }],
  },
];

export const languages: Languages = {
  game: "fi",
  languages: [
    { id: 1, code: "en-us", name: "English (US)", native: "English (US)", indexed: true, tables: 5499 },
    { id: 4, code: "de", name: "German", native: "Deutsch", indexed: false, tables: 3673 },
    { id: 11, code: "fi", name: "Finnish", native: "Suomi", indexed: true, tables: 3639 },
  ],
};

/** The television's catalog name and pie menu text in German. No fixture has Finnish, the game's language, so the
 *  other tests see English. */
export const GERMAN_NAME = "Trottco 27 MultiVid IV Fernseher";
export const GERMAN_MENU = "Fernsehen";

/** An object or listing row in `lang`, with its English alongside where that differs. */
function localized<T extends { key: string; name: string | null; name_en: string | null }>(
  o: T,
  lang: string | null,
): T {
  if (lang !== "de" || o.key !== object.key) return o;
  return { ...o, name: GERMAN_NAME, name_en: o.name };
}

function objectIn(lang: string | null): GameObject {
  if (lang !== "de") return object;
  const interactions = object.interactions.map((it) =>
    it.menu === "Watch" ? { ...it, menu: GERMAN_MENU, menu_en: it.menu } : it,
  );
  return { ...localized(object, lang), interactions };
}

const patternOf = (
  over: Partial<PatternSummary> & Pick<PatternSummary, "kind" | "name" | "subsort">,
): PatternSummary => ({
  uri: `plumb:pattern/${over.kind}/${over.name}`,
  source: "xobj",
  description: null,
  pattern: null,
  guid: null,
  price: 10,
  surface: "",
  listed: true,
  deprecated: false,
  material: `${over.kind}_${over.name.toLowerCase().replaceAll(" ", "")}`,
  material_key: `plumb:TXMT/1C0532FA/FF000000/${over.name.length}`,
  texture_key: `plumb:TXTR/1C0532FA/FF000000/${over.name.length}`,
  texture_name: `${over.kind}-${over.name.toLowerCase().replaceAll(" ", "")}_txtr`,
  thumbnail: false,
  scale_u: 1,
  scale_v: 1,
  resource: `plumb:CCA8E925/4C8CC5C0/${over.name.length}`,
  pack: "Base",
  layer: "game",
  rel: "Res/Catalog/Patterns/catpatterns.bundle.package",
  provenance: null,
  mod_name: null,
  ...over,
});

/** Floors and walls: two carpets and a tile at a larger scale, a script's deprecated floor that has no texture, a
 *  floor from a mod in the game folder, and walls in two subsorts. */
export const patternList: PatternSummary[] = [
  patternOf({ kind: "floor", name: "Harvest Carpet", subsort: "carpet", guid: 0x0cc1b64a, surface: "cpet" }),
  patternOf({ kind: "floor", name: "Fern Carpet", subsort: "carpet", pack: "EP2", thumbnail: true }),
  patternOf({ kind: "floor", name: "Abstract Truth", subsort: "stone", scale_u: 2, scale_v: 2, price: 120 }),
  patternOf({
    kind: "floor",
    name: "Cedar Planks",
    subsort: "wood",
    pack: "Base",
    provenance: "added",
    mod_name: "Color Enable Package",
    rel: "Res/Catalog/CEP-EXTRA_Floors.package",
  }),
  patternOf({
    kind: "floor",
    name: "starburstRedBlack",
    subsort: "carpet",
    source: "script",
    pattern: "starburstRedBlack",
    listed: false,
    deprecated: true,
    resource: null,
    material_key: null,
    texture_key: null,
    texture_name: null,
    rel: "Res/Catalog/Scripts/floorPatterns.txt",
  }),
  patternOf({ kind: "wall", name: "Olive Drab Paint", subsort: "paint", description: "A dab of olive." }),
  patternOf({ kind: "wall", name: "Striped Wallpaper", subsort: "wallpaper", pack: "EP2" }),
];

const textProperty = (name: string, value: string) => ({ name, kind: "string", value });

/** The XOBJ at `key` as a table of its properties, with its pattern. */
function recordOf(key: string): CatalogRecord {
  const pattern = patternList.find((p) => p.resource === key) ?? null;
  return {
    key,
    pattern,
    properties: pattern
      ? [
          textProperty("name", pattern.name),
          textProperty("material", pattern.material),
          textProperty("subsort", pattern.subsort),
          { name: "guid", kind: "uint32", value: String(pattern.guid ?? 0) },
          textProperty("type", pattern.kind),
        ]
      : [textProperty("name", "Unknown")],
  };
}

/** The page of patterns `url` asks for: a kind, the ones the catalog offers unless it says hidden, and a limit. */
function patternsIn(url: URL): ApiPage<PatternSummary> {
  const kind = url.searchParams.get("kind");
  const hidden = url.searchParams.get("hidden") === "true";
  const items = patternList.filter((p) => (!kind || p.kind === kind) && (hidden || p.listed));
  return { total: items.length, offset: 0, items: items.slice(0, Number(url.searchParams.get("limit") ?? 100)) };
}

/** The page of objects under `category`, or of all of them for the empty path. */
function objectsIn(category: string, lang: string | null): ApiPage<ObjectSummary> {
  const items = objectList
    .filter((o) => !category || o.category === category || o.category.startsWith(`${category}/`))
    .map((o) => localized(o, lang));
  return { total: items.length, offset: 0, items };
}

const hit = (kind: SearchKind, key: string, found: string, index: number | null = null): SearchHit => ({
  key,
  kind,
  text: found,
  index,
  language: null,
  layer: "game",
  pack: "SP9",
  rel: "TSData/Res/Objects/objects.package",
});

export const searchHits: SearchHit[] = [
  hit("object", object.key, object.name!),
  hit("tree", `plumb:BHAV/${GLOBALS}/2010`, "Interaction - Watch"),
  hit("string", `plumb:STR#/${TV}/012D`, "Watch Movie", 0),
  { ...hit("lua", "plumb:lua/GetTemp", "GetTemp(p1: integer) -> number"), pack: "", rel: "" },
];

/** The search hits whose text contains `query`, ignoring case. */
const search = (query: string) => searchHits.filter((h) => h.text.toLowerCase().includes(query.toLowerCase()));

const luaFn = (over: Partial<LuaFunction> & Pick<LuaFunction, "id" | "name">): LuaFunction => ({
  call: "function",
  states: ["vm", "ui"],
  params: [],
  variadic: false,
  results: 0,
  result_types: [],
  effect: "world_read",
  errors: [],
  address: "0x900000",
  ...over,
});

/** A slice of the game's Lua API: two globals, a namespace and a class with a constant. */
export const lua: LuaApi = {
  lua: "5.0",
  states: [
    { name: "ui", description: "the UI system's state; globals and classes, no frame access" },
    { name: "vm", description: "the state that runs primitive 0x7E scripts" },
  ],
  effects: [
    { name: "frame_read", description: "reads the running stack frame" },
    { name: "frame_write", description: "writes the running stack frame" },
    { name: "world_read", description: "reads the game world" },
  ],
  owners: [
    {
      name: "",
      kind: "global",
      constants: [],
      functions: [
        luaFn({
          id: "plumb:lua/GetTemp",
          name: "GetTemp",
          states: ["vm"],
          params: [{ index: 1, types: ["integer"] }],
          results: 1,
          result_types: ["number"],
          effect: "frame_read",
          address: "0x9006f0",
        }),
        luaFn({
          id: "plumb:lua/SetTemp",
          name: "SetTemp",
          states: ["vm"],
          params: [
            { index: 1, types: ["integer"] },
            { index: 2, types: ["number"] },
          ],
          effect: "frame_write",
          errors: ["temp index out of range"],
        }),
      ],
    },
    {
      name: "nWorld",
      kind: "namespace",
      constants: [],
      functions: [luaFn({ id: "plumb:lua/nWorld.GetSnowLevel", name: "GetSnowLevel", call: "field", results: 1 })],
    },
    {
      name: "Inventory",
      kind: "class",
      constants: [{ name: "kMaxTokens", value: "64" }],
      functions: [luaFn({ id: "plumb:lua/Inventory:getCount", name: "getCount", call: "method", results: 1 })],
    },
  ],
};

/** References of any key: the television's tree calls it at node 1 and its pie menu runs it; it calls Idle. */
export const referencesOf = (key: string): References => ({
  key,
  name: "Idle",
  note: null,
  incoming: [
    {
      key: `plumb:BHAV/${GLOBALS}/2010`,
      name: "Interaction - Watch",
      layer: "game",
      package: PACKAGE,
      pack: "SP9",
      rel: "TSData/Res/Objects/objects.package",
      site: 1,
      via: "call",
      sub: null,
      symbol: null,
    },
    {
      key: `plumb:TTAB/${TV}/80`,
      name: null,
      layer: "game",
      package: PACKAGE,
      pack: "Base",
      rel: "TSData/Res/Objects/objects.package",
      site: 0,
      via: "action",
      sub: null,
      symbol: null,
    },
  ],
  more_incoming: 0,
  outgoing: [
    {
      site: 0,
      via: "call",
      type_name: "BHAV",
      scope: "global",
      instance: 0x118,
      sub: null,
      targets: [{ key: "plumb:BHAV/7FD46CD0/118", name: "Idle" }],
      depends_on_object: false,
      symbol: null,
    },
  ],
});

export const FIX = "C:/Users/me/Documents/EA Games/The Sims 2/Downloads/Fixes/tv-fix.package";
const SET = "C:/Users/me/Documents/EA Games/The Sims 2/Downloads/Sets/tv-set.package";

/** Two mods: a fix over the game's strings, and a set that shares the fix's tuning and wins it. */
export const mods: Mods = {
  packages: [
    {
      path: FIX,
      rel: "Downloads/Fixes/tv-fix.package",
      position: 0,
      entries: 3,
      adds: 1,
      overrides_game: 1,
      conflicts: 1,
      wins: 0,
      identical: 0,
    },
    {
      path: SET,
      rel: "Downloads/Sets/tv-set.package",
      position: 1,
      entries: 2,
      adds: 1,
      overrides_game: 0,
      conflicts: 1,
      wins: 1,
      identical: 0,
    },
  ],
};

const grouped = (over: Partial<Conflict> & Pick<Conflict, "key" | "category">): Conflict => ({
  name: null,
  type_name: over.key.replace(/^plumb:/, "").split("/")[0],
  copies: [],
  identical: false,
  overrides_game: false,
  ...over,
});
const copyIn = (pkg: string, position: number, hash = "d".repeat(32)) => ({ package: pkg, hash, position });

const EXTRA = ["a", "b", "c", "d"].map((n) => `C:/Downloads/Extra/${n}.package`);
export const HAIR_BASE = "C:/Downloads/Hair/hair-base.package";
export const HAIR_PATCH = "C:/Downloads/Hair/hair-patch.package";
export const LATE_PATCH = "C:/Downloads/Late/lamp-fix.package";
export const LATE_BASE = "C:/Downloads/Late/lamp.package";

/** The two mods' conflicts, a patch that applies, and a patch whose base loads after it. */
const conflictGroups: ConflictGroups = {
  duplicates: 3,
  groups: [
    {
      packages: [FIX, SET],
      folder: null,
      patch: null,
      categories: ["behaviour", "text"],
      items: [
        grouped({
          key: `plumb:BCON/${TV}/1001`,
          name: "Tuning",
          category: "behaviour",
          overrides_game: true,
          copies: [copyIn(SET, 1), copyIn(FIX, 0, OLDER)],
        }),
        grouped({
          key: `plumb:STR#/${TV}/0300`,
          name: "Channel names",
          category: "text",
          // tv-fix has the same copy as tv-set; of the rest, two mods share one content and two another.
          copies: [
            copyIn(SET, 5),
            copyIn(FIX, 4),
            ...EXTRA.map((p, i) => copyIn(p, 3 - i, i < 2 ? OLDER : "9".repeat(32))),
          ],
        }),
      ],
    },
    {
      packages: [HAIR_BASE, ...EXTRA, HAIR_PATCH],
      folder: "Hair",
      patch: { patch: HAIR_PATCH, base: HAIR_BASE, applies: true, signals: ["adds nothing", "same keys as the base"] },
      categories: ["visual"],
      items: [
        grouped({
          key: "plumb:TXTR/1C0532FA/90",
          name: "hair-brown",
          category: "visual",
          // The base has the same copy as the patch, which is the first one the patch overrides.
          copies: [copyIn(HAIR_PATCH, 7), copyIn(HAIR_BASE, 6), ...EXTRA.map((p, i) => copyIn(p, 3 - i, OLDER))],
        }),
      ],
    },
    {
      packages: [LATE_PATCH, LATE_BASE],
      folder: null,
      patch: { patch: LATE_PATCH, base: LATE_BASE, applies: false, signals: ["same keys as the base"] },
      categories: ["other"],
      items: [
        grouped({
          key: "plumb:XOBJ/1C0532FA/5",
          name: "lamp-effect",
          category: "other",
          copies: [copyIn(LATE_BASE, 9), copyIn(LATE_PATCH, 8, OLDER)],
        }),
      ],
    },
  ],
};

/** The resources every mod has with the same contents. */
const duplicates: Conflict[] = [77, 78, 79].map((n) =>
  grouped({
    key: `plumb:TXTR/1C0532FA/${n}`,
    name: `tv-screen-${n}`,
    category: "other",
    identical: true,
    copies: [copyIn(SET, 1, "e".repeat(32)), copyIn(FIX, 0, "e".repeat(32))],
  }),
);

export const modKey = (over: Partial<ModKey> & Pick<ModKey, "key">): ModKey => ({
  name: null,
  type_name: over.key.replace(/^plumb:/, "").split("/")[0],
  wins: true,
  winner: null,
  beneath: null,
  hash: "d".repeat(32),
  same_as_beneath: false,
  ...over,
});

/** What a mod does with each of its keys. */
export function modDetail(path: string): ModDetail {
  const tuning = `plumb:BCON/${TV}/1001`;
  if (path === SET)
    return {
      path,
      adds: [modKey({ key: `plumb:BCON/${TV}/1002`, name: "Set tuning" })],
      overrides_game: [],
      conflicts: [modKey({ key: tuning, name: "Tuning", beneath: { package: FIX, layer: "user", hash: OLDER } })],
      more: { adds: 0, overrides_game: 0, conflicts: 0 },
      identical: { adds: 0, overrides_game: 0, conflicts: 0 },
      types: [{ type_name: "BCON", count: 2 }],
      with: [{ path: FIX, keys: 1, wins: 1 }],
      lua_no_effect: 0,
    };
  return {
    path,
    adds: [modKey({ key: `plumb:STR#/${TV}/0200`, name: "Fix strings" })],
    overrides_game: [
      modKey({
        key: `plumb:STR#/${TV}/012D`,
        beneath: { package: PACKAGE, layer: "game", hash: "0".repeat(32) },
        hash: MOD,
      }),
    ],
    conflicts: [
      modKey({
        key: tuning,
        name: "Tuning",
        wins: false,
        winner: SET,
        hash: OLDER,
        beneath: { package: PACKAGE, layer: "game", hash: "0".repeat(32) },
      }),
      modKey({
        key: "plumb:TXTR/1C0532FA/77",
        name: "tv-screen",
        wins: false,
        winner: SET,
        same_as_beneath: true,
        beneath: { package: SET, layer: "user", hash: "e".repeat(32) },
      }),
    ],
    more: { adds: 0, overrides_game: 0, conflicts: 0 },
    identical: { adds: 0, overrides_game: 0, conflicts: 1 },
    types: [
      { type_name: "STR#", count: 2 },
      { type_name: "BCON", count: 1 },
    ],
    with: [{ path: SET, keys: 1, wins: 0 }],
    lua_no_effect: 0,
  };
}

const gamePackage = (
  pack: string,
  rel: string,
  provenance: Package["provenance"],
  confidence: Package["confidence"],
  evidence: string[],
): Package => ({
  path: `G:/TS2/${pack}/TSData/${rel}`,
  layer: "game",
  pack,
  rel,
  role: "live",
  position: null,
  size: 2000,
  entries: 4,
  error: null,
  provenance,
  confidence,
  evidence,
});

/** A Color Enable Package file, sure; a replaced Maxis file, probably. */
export const CEP = gamePackage("Base", "Res/Sims3D/_EnableColorOptionsMMAT.package", "added", "high", [
  "known_mod:cep",
  "date_outlier",
]);
export const CAS = gamePackage("EP6", "Res/GlobalLots/CAS!.package", "maxis_replaced", "medium", ["sibling_mismatch"]);
const hood = (pack: string, n: string) =>
  gamePackage(pack, `Res/NeighborhoodTemplate/${n}/${n}.package`, "unknown", "low", ["date_outlier"]);

/** The game folder's mods: CEP, the replaced lot, and three premade neighbourhoods in two packs. */
const gameMods: GameMods = {
  groups: [
    { kind: "known", name: "Color Enable Package", packages: [CEP] },
    { kind: "replaced", name: null, packages: [CAS] },
    { kind: "neighbourhoods", name: null, packages: [hood("Base", "N001"), hood("Base", "N002"), hood("EP1", "E001")] },
  ],
};

/** A pet breed in the user folder, unchanged or rewritten by the game. */
const breed = (file: string, provenance: "maxis" | "maxis_replaced"): Package => ({
  path: `C:/Users/Sim/Documents/EA Games/The Sims 2/PetBreeds/${file}`,
  layer: "user",
  pack: "",
  rel: `PetBreeds/${file}`,
  role: "live",
  position: 1,
  size: 7000,
  entries: 4,
  error: null,
  provenance,
  confidence: "high",
  evidence: [provenance === "maxis" ? "template_match" : "template_changed"],
});

/** The game's objects package, the game folder's mods, the fix mod and two pet breeds. */
const packageList: ApiPage<Package> = {
  total: 6,
  offset: 0,
  items: [
    CEP,
    CAS,
    {
      path: PACKAGE,
      layer: "game",
      pack: "SP9",
      rel: "Res/Objects/objects.package",
      role: "live",
      position: 0,
      size: 1000,
      entries: 26,
      error: null,
      provenance: "maxis",
      confidence: "medium",
      evidence: [],
    },
    {
      path: FIX,
      layer: "user",
      pack: "",
      rel: "Downloads/Fixes/tv-fix.package",
      role: "live",
      position: 0,
      size: 300,
      entries: 3,
      error: null,
      provenance: null,
      confidence: null,
      evidence: [],
    },
    breed("0x11ba7964_Collie.package", "maxis"),
    breed("0x11de4c87_Husky.package", "maxis_replaced"),
  ],
};

export const entry = (
  idx: number,
  type_name: string,
  instance: number,
  size: number,
  name: string | null = null,
): Entry => ({
  idx,
  key: `plumb:${type_name}/${TV}/${instance.toString(16).toUpperCase()}`,
  type_name,
  type_id: 0,
  group: 0x7f2785fb,
  instance,
  resource: 0,
  stored: size,
  size,
  hash: "f".repeat(32),
  name,
});

/** Any package's resources: the fix's two string tables and its tuning. */
export const entries: ApiPage<Entry> = {
  total: 3,
  offset: 0,
  items: [
    entry(0, "STR#", 0x12d, 120),
    entry(1, "STR#", 0x200, 80),
    entry(2, "BCON", 0x1001, 40, "Tuning - Television"),
  ],
};

/** Any texture: a red pixel, as PNG. */
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==",
  "base64",
);

/** Any texture's size, format and mips. */
/** The television's colour options: its default wood and a black one, each over the body and the screen. */
const colourOptions = (key: string): ColourOptions => ({
  guid: object.guid,
  swatches:
    key === object.key
      ? [
          {
            family: "{B2}",
            default: false,
            materials: [
              {
                key: `plumb:MMAT/${TV}/3`,
                model: "tv_cheap",
                subset: "body",
                material: "tv_cheap_black_txmt",
                material_key: null,
              },
            ],
          },
          {
            family: "{C3}",
            default: true,
            materials: [
              {
                key: `plumb:MMAT/${TV}/2`,
                model: "tv_cheap",
                subset: "screen",
                material: "tv_cheap_screen_txmt",
                material_key: "plumb:TXMT/1C0532FA/FFF66E28/0A1B2C3D",
              },
            ],
          },
          {
            family: "{A1}",
            default: true,
            materials: [
              {
                key: `plumb:MMAT/${TV}/1`,
                model: "tv_cheap",
                subset: "body",
                material: "tv_cheap_wood_txmt",
                material_key: "plumb:TXMT/1C0532FA/FFF66E28/FB7B4E4C",
              },
            ],
          },
        ]
      : [],
});

/** The key of the television screen's texture. */
export const SCREEN = "plumb:TXTR/1C0532FA/FF9696D7/D14C2A38";

/** Any material: the television screen, its base texture loaded and its normal map composed at run time. */
export const material: Material = {
  name: "tv_screen_txmt",
  description: "tv screen",
  kind: "StandardMaterial",
  properties: [
    { name: "stdMatDiffCoef", value: "1,0.5,0,1" },
    { name: "stdMatAlphaBlendMode", value: "none" },
  ],
  textures: [
    { property: "stdMatBaseTextureName", name: "tv-screen", key: SCREEN },
    { property: "stdMatNormalMapTextureName", name: "tv-normal", key: null },
  ],
};

export const texture: Texture = {
  name: "tv-screen",
  width: 64,
  height: 32,
  format: "DXT1",
  alpha: false,
  images: 1,
  mips: [
    { width: 64, height: 32 },
    { width: 32, height: 16 },
  ],
};

const BYTES = Buffer.from([
  0x00,
  0x00,
  0x80,
  0x3f,
  ...Buffer.from("Tuning"),
  ...Array.from({ length: 30 }, (_, i) => i),
]);

/** The per-user annotation folder, and the tree's annotation file in it; the daemon gives paths absolute. */
const ANNOTATIONS = "C:/Plumb/annotations/";
export const ANNOTATION_FILE = `${ANNOTATIONS}semiglobals/televisionglobals/2010 interaction-watch.toml`;

/** Serves the fixtures in place of the daemon. */
export async function mockDaemon(page: Page) {
  const sockets: { send: (message: string) => void }[] = [];
  await page.routeWebSocket(/\/api\/events/, (ws) => {
    sockets.push(ws);
    ws.send(JSON.stringify({ type: "hello", version: "0.1.0" }));
  });
  // The tree's annotation file, which edits change; there is none until the first edit.
  let file: SourceAnnotations | null = null;
  await page.route("**/api/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === "/api/bytes") return route.fulfill({ body: BYTES, contentType: "application/octet-stream" });
    // Images and the 3D viewer's model, which names its textures as images; like the daemon, only requests with the
    // token are answered.
    if (url.pathname === "/api/image" || url.pathname === "/api/model") {
      if (!route.request().headers().authorization)
        return route.fulfill({ status: 401, json: { message: "no token" } });
      return url.pathname === "/api/model"
        ? route.fulfill({
            body: testGlb(url.searchParams.get("colour") ?? undefined),
            contentType: "model/gltf-binary",
          })
        : route.fulfill({ body: PNG, contentType: "image/png" });
    }
    // Only the Fern Carpet has a thumbnail in the seed caches.
    if (url.pathname === "/api/pattern/thumbnail")
      return url.searchParams.get("uri") === "plumb:pattern/floor/Fern Carpet"
        ? route.fulfill({ body: PNG, contentType: "image/png" })
        : route.fulfill({ status: 404, json: { message: "no thumbnail" } });
    // Only the television has a thumbnail in the seed caches.
    if (url.pathname === "/api/thumbnail")
      return url.searchParams.get("key") === object.key
        ? route.fulfill({ body: PNG, contentType: "image/png" })
        : route.fulfill({ status: 404, json: { message: "no thumbnail" } });
    if (url.pathname === "/api/open" && route.request().method() === "POST") {
      const { path } = route.request().postDataJSON() as OpenFile;
      if (path.startsWith(ANNOTATIONS)) return route.fulfill({ status: 204 });
      return route.fulfill({ status: 400, json: { message: `${path} is not in an annotation folder` } });
    }
    if (url.pathname === "/api/annotate" && route.request().method() === "POST") {
      const edit = route.request().postDataJSON() as Annotate;
      file ??= {
        path: ANNOTATION_FILE,
        stale: false,
        variables: [],
        comments: [],
      };
      applyEdit(file, edit);
      const address = `plumb:tree/${GLOBALS}/2010`;
      for (const ws of sockets) ws.send(JSON.stringify({ type: "annotated", tree: address }));
      return route.fulfill({ json: { tree: address, path: file.path } });
    }
    const key = url.searchParams.get("key") ?? "";
    const lang = url.searchParams.get("lang");
    const answers: Endpoints = {
      status,
      packs: [
        {
          code: "Base",
          name: "The Sims 2",
          layer: "game",
          live: 40,
          entries: 26,
          history: 0,
          locale: 12,
          template: 3,
          save: 0,
        },
        {
          code: "SP9",
          name: "Mansion & Garden Stuff",
          layer: "game",
          live: 2,
          entries: 26,
          history: 5,
          locale: 0,
          template: 0,
          save: 0,
        },
        { code: "User", name: "User", layer: "user", live: 2, entries: 3, history: 0, locale: 0, template: 0, save: 0 },
      ],
      packages: packageList,
      entries,
      object: objectIn(lang),
      library: libraryEntity,
      tree,
      callers,
      callees,
      graph: graphOf(url.searchParams.get("copy")),
      read: readOf(key, url.searchParams.get("copy")),
      source: sourceOf(
        (url.searchParams.get("syntax") ?? "sima") as Syntax,
        url.searchParams.get("owner"),
        file,
        url.searchParams.get("copy"),
      ),
      overrides: stack(key),
      references: referencesOf(key),
      history: { key, files: [] },
      catalog,
      languages,
      lua,
      texture,
      material,
      colours: colourOptions(key),
      mods,
      "game-mods": gameMods,
      "mods/package": modDetail(url.searchParams.get("path") ?? ""),
      "compare/bytes": bytesDiff(url.searchParams.get("a") ?? ""),
      "type-summaries": typeSummaries,
      "conflicts/groups": conflictGroups,
      "conflicts/duplicates": {
        total: duplicates.length,
        items: duplicates.slice(
          Number(url.searchParams.get("offset") ?? 0),
          Number(url.searchParams.get("offset") ?? 0) + Number(url.searchParams.get("limit") ?? duplicates.length),
        ),
      },
      objects: objectsIn(url.searchParams.get("category") ?? "", lang),
      patterns: patternsIn(url),
      record: recordOf(url.searchParams.get("key") ?? ""),
      search: search(url.searchParams.get("text") ?? ""),
      "search/page": { hits: [], offset: 0, has_more: false },
    };
    const name = url.pathname.replace(/^\/api\//, "") as keyof Endpoints;
    if (!(name in answers)) return route.fulfill({ status: 404, json: { message: `no mock for ${name}` } });
    return route.fulfill({ json: answers[name] });
  });
}
