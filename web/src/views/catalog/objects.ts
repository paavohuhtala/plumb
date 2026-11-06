// Shared by the object list and the inspector: how an object summary's values read, and how a list sorts.
import type { ObjectSummary } from "../../api/ObjectSummary";
import { num } from "../../lib/format";

/** Needs in the catalog's order, with their names. */
export const NEEDS: [string, string][] = [
  ["hunger", "Hunger"],
  ["comfort", "Comfort"],
  ["hygiene", "Hygiene"],
  ["bladder", "Bladder"],
  ["energy", "Energy"],
  ["fun", "Fun"],
  ["environment", "Environment"],
  ["scratch", "Scratch"],
  ["chew", "Chew"],
];

export const needName = (need: string) => NEEDS.find(([n]) => n === need)?.[1] ?? need;

export const money = (price: number) => `§${num(price)}`;

export const rating = (o: ObjectSummary, need: string) => o.ratings.find((r) => r.need === need)?.value ?? 0;

/** The pack, or Downloads for user content. */
export const packOf = (o: ObjectSummary) => o.pack ?? "Downloads";

/** The GUID from `plumb:object/<guid>`, as 0x hex. */
export const guidOf = (o: ObjectSummary) => `0x${o.uri.split("/").pop()}`;

export type SortKey = "name" | "category" | "price" | "pack" | "library" | `need:${string}`;
export type Sort = { key: SortKey; desc: boolean };

/** Numbers sort largest first when first picked; names and other text, A to Z. */
export const firstDesc = (key: SortKey) => key === "price" || key.startsWith("need:");

export function sortObjects(objects: ObjectSummary[], sort: Sort, categoryName: (path: string) => string) {
  const value = (o: ObjectSummary): string | number => {
    if (sort.key === "price") return o.price;
    if (sort.key.startsWith("need:")) return rating(o, sort.key.slice(5));
    if (sort.key === "category") return categoryName(o.category);
    if (sort.key === "pack") return packOf(o);
    if (sort.key === "library") return o.library ?? "";
    return o.name;
  };
  const sign = sort.desc ? -1 : 1;
  return objects.toSorted((a, b) => {
    const x = value(a);
    const y = value(b);
    // Numeric collation puts EP2 before EP10.
    const order =
      typeof x === "number" && typeof y === "number"
        ? x - y
        : String(x).localeCompare(String(y), undefined, { numeric: true });
    return order * sign || a.name.localeCompare(b.name);
  });
}

/** Whether `needle` (lowercased) is in the name, its English, the definition, GUID or library. */
export const matches = (o: ObjectSummary, needle: string) =>
  [o.name, o.name_en ?? "", o.definition ?? "", guidOf(o), o.library ?? ""].some((s) =>
    s.toLowerCase().includes(needle),
  );
