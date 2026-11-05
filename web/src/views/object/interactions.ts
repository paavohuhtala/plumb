// How an interaction's flags and advertisements read: who can use it, what it advertises, and its other flags.
import type { Advert } from "../../api/Advert";

/** Human ages, youngest first, by flag and name. */
const AGES: [string, string][] = [
  ["babies", "babies"],
  ["toddlers", "toddlers"],
  ["children", "children"],
  ["teens", "teens"],
  ["adults", "adults"],
  ["elders", "elders"],
];

const PETS = [
  "puppies",
  "kittens",
  "adult_small_dogs",
  "adult_big_dogs",
  "adult_cats",
  "elder_small_dogs",
  "elder_big_dogs",
  "elder_cats",
];

/** Flags that say who can use an interaction rather than how it runs. */
const WHO_FLAGS = new Set([...AGES.map(([f]) => f), ...PETS, "visitor", "not_children", "not_adults"]);

/** The age groups an advertisement names when it covers every human age. */
const ALL_GROUPS = ["adult", "child", "toddler", "teen", "elder"];
const GROUP_NAMES: Record<string, string> = {
  adult: "adults",
  child: "children",
  toddler: "toddlers",
  teen: "teens",
  elder: "elders",
};

const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function list(items: string[]) {
  return items.length < 2 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;
}

/** The human ages a run of three or more as a range ("teens to elders"), otherwise listed. */
function ages(flags: Set<string>): string {
  // Formats before 0x54 have no age flags: they allow adults and children unless a flag excludes them.
  const old = !AGES.some(([f]) => flags.has(f)) && !PETS.some((p) => flags.has(p));
  const on = old
    ? AGES.filter(
        ([f]) => (f === "adults" && !flags.has("not_adults")) || (f === "children" && !flags.has("not_children")),
      )
    : AGES.filter(([f]) => flags.has(f));
  const first = AGES.findIndex(([f]) => f === on[0]?.[0]);
  const contiguous = on.every(([f], i) => AGES[first + i]?.[0] === f);
  if (on.length >= 3 && contiguous) return `${on[0][1]} to ${on.at(-1)![1]}`;
  return list(on.map(([, name]) => name));
}

function pets(flags: Set<string>): string {
  const cats = PETS.some((p) => flags.has(p) && (p.endsWith("cats") || p === "kittens"));
  const dogs = PETS.some((p) => flags.has(p) && (p.endsWith("dogs") || p === "puppies"));
  return list([cats && "cats", dogs && "dogs"].filter((x): x is string => !!x));
}

/** Who can use an interaction, such as "Teens to elders, visitors"; empty when no one can. */
export function who(flags: string[]): string {
  const set = new Set(flags);
  const groups = [ages(set), pets(set)].filter(Boolean);
  if (!groups.length) return "";
  const out = capitalize(list(groups));
  return set.has("visitor") ? `${out}, visitors` : out;
}

/** The flags other than who can use it, as words. */
export function otherFlags(flags: string[]): string[] {
  return flags.filter((f) => !WHO_FLAGS.has(f)).map((f) => capitalize(f.replaceAll("_", " ")));
}

const signed = (n: number) => (n > 0 ? `+${n}` : `${n}`);

/** An advertisement in short, as in "Fun +10". */
export const advertShort = (a: Advert) => `${capitalize(a.motive.replaceAll("_", " "))} ${signed(a.delta)}`;

/** An advertisement in full: its minimum, and its age groups when it doesn't cover them all. */
export function advertLong(a: Advert): string {
  const all = ALL_GROUPS.every((g) => a.groups.includes(g));
  const groups = a.groups.map((g) => GROUP_NAMES[g] ?? g.replaceAll("_", " "));
  return `${advertShort(a)}, min ${a.min}${all ? "" : `, for ${list(groups)}`}`;
}
