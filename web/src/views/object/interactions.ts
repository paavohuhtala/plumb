// How an interaction's users, flags and advertisements read: who can use it, what it advertises, and its other flags.
import type { Advert } from "../../api/Advert";

/** Human ages, youngest first, as the daemon names them in `who`. */
const AGES = ["babies", "toddlers", "children", "teens", "adults", "elders"];

/** Animals in `who`: by age and size, or by species alone in formats before 0x54. */
const CATS = new Set(["cats", "kittens", "adult_cats", "elder_cats"]);
const DOGS = new Set(["dogs", "puppies", "adult_small_dogs", "adult_big_dogs", "elder_small_dogs", "elder_big_dogs"]);

/** Flags that say who can use an interaction rather than how it runs. */
const WHO_FLAGS = new Set([...AGES, ...CATS, ...DOGS, "visitor", "not_children", "not_adults"]);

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

/** The human ages: a run of three or more as a range ("teens to elders"), otherwise listed. */
function ages(who: Set<string>): string {
  const on = AGES.filter((a) => who.has(a));
  const first = AGES.indexOf(on[0]);
  const contiguous = on.every((a, i) => AGES[first + i] === a);
  if (on.length >= 3 && contiguous) return `${on[0]} to ${on.at(-1)}`;
  return list(on);
}

function animals(who: Set<string>): string {
  const cats = [...who].some((w) => CATS.has(w));
  const dogs = [...who].some((w) => DOGS.has(w));
  return list([cats && "cats", dogs && "dogs"].filter((x): x is string => !!x));
}

/** Who can use an interaction, from its `who` and whether visitors can, such as "Teens to elders, visitors";
 *  empty when no one can. */
export function whoText(who: string[], flags: string[]): string {
  const set = new Set(who);
  const groups = [ages(set), animals(set)].filter(Boolean);
  if (!groups.length) return "";
  const out = capitalize(list(groups));
  return flags.includes("visitor") ? `${out}, visitors` : out;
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
