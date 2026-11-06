// Any resource that isn't an object or a tree: its contents (text form or bytes), the copies of it the game
// loads and its history across the packs, and a comparison of two of its versions.
import type { ResourcePart } from "../../route";
import { navigate } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { VersionDiff } from "../diff/VersionDiff";
import { Overrides } from "../overrides/Overrides";
import { Contents } from "./Contents";
import { PackHistory } from "./PackHistory";
import styles from "./ResourcePage.module.css";

type View = ResourcePart | "contents";

const VIEWS = [
  ["contents", "Contents"],
  ["copies", "Copies"],
  ["compare", "Compare"],
] as const;

/** A key's type, and its group and instance: `plumb:STR#/7F2785FB/012D` reads as `STR#` and `7F2785FB/012D`. */
export function keyParts(key: string): [string, string] {
  const [type, ...rest] = key.replace(/^plumb:/, "").split("/");
  return [type, rest.join("/")];
}

export function ResourcePage({ resourceKey, part }: { resourceKey: string; part?: ResourcePart }) {
  const view: View = part ?? "contents";
  const [type, id] = keyParts(resourceKey);
  const show = (v: View) =>
    navigate(
      v === "contents" ? { view: "resource", key: resourceKey } : { view: "resource", key: resourceKey, part: v },
    );
  return (
    <div className={styles.view}>
      <LocationBar crumbs={[{ name: type }, { name: id }]}>
        <Segmented label="View" options={VIEWS} value={view} onChange={show} />
      </LocationBar>
      <div className={styles.scroller}>
        <div className={styles.page}>
          {view === "contents" && <Contents resourceKey={resourceKey} />}
          {view === "copies" && (
            <>
              <section className={styles.sect} aria-label="Copies">
                <Overrides resourceKey={resourceKey} fields />
              </section>
              <PackHistory resourceKey={resourceKey} />
            </>
          )}
          {view === "compare" && <VersionDiff resourceKey={resourceKey} />}
        </div>
      </div>
    </div>
  );
}
