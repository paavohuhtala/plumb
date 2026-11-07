// The conflicts grouped by the mods involved, as `/api/conflicts/groups` and `/api/conflicts/duplicates` answer.
// These match the daemon's types until the generated ones in src/api replace them.
import type { Conflict } from "../api/Conflict";

/** What is likely to change when the copy in use isn't the one wanted; Behaviour is the one that breaks things. */
export type ConflictCategory = "Behaviour" | "Visual" | "Text" | "Other";

export type GroupedConflict = Conflict & { category: ConflictCategory };

/** A group that is one mod changing another on purpose. */
export type ConflictPatch = {
  /** The mods' package paths. */
  patch: string;
  base: string;
  /** Whether the patch loads after its base, so it takes effect. */
  applies: boolean;
  /** What the daemon saw that makes it a patch. */
  signals: string[];
};

/** The conflicts between one set of mods. */
export type ConflictGroup = {
  /** Package paths in load order, the one the game uses last. */
  packages: string[];
  /** The folder all of them are in, if they share one. */
  folder: string | null;
  patch: ConflictPatch | null;
  /** The categories of its conflicts, most severe first. */
  categories: ConflictCategory[];
  items: GroupedConflict[];
};

export type ConflictGroups = { groups: ConflictGroup[]; duplicates: number };

export type ConflictPage = { items: GroupedConflict[]; total: number };
