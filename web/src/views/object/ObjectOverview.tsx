// An object's overview: what the catalog says, its colours, its identity and a way into each of its parts.
import { type ReactNode } from "react";
import type { Named } from "../../api/Named";
import type { Object as GameObject } from "../../api/Object";
import { categoryName } from "../../lib/catalog";
import { useCatalog } from "../../lib/queries";
import { navigate, type ObjectPart } from "../../route";
import { Icon, type IconName } from "../../ui/Icon";
import { Thumbnail } from "../../ui/Thumbnail";
import { money, needName } from "../catalog/objects";
import { Overrides } from "../overrides/Overrides";
import { Colours } from "./Colours";
import { KeyLink } from "../../ui/KeyLink";
import styles from "./ObjectPage.module.css";
import { bareKey, instanceHex } from "../../lib/keys";
import { count, hex } from "../../lib/format";
import { ModLink } from "./ModLink";
import { Sect } from "./Sect";
import { tableName } from "./ObjectTables";

/** Names in a short list: the first two, then how many more. */
const firstNames = (names: string[]) =>
  names.length > 2 ? `${names.slice(0, 2).join(", ")} and ${names.length - 2} more` : names.join(" and ");

/** Opens a diff of the object definition the game hides, `hidden`, against the one it uses, `used`. */
const compare = (hidden: string, used: string) => navigate({ view: "diff", a: hidden, b: used });

/** Another copy of the same GUID, by its key: it usually has the same name. */
const copyName = (n: Named): Named => ({ key: n.key, name: bareKey(n.key) });

function Fact({ term, code, children }: { term: string; code?: boolean; children: ReactNode }) {
  return (
    <div>
      <dt>{term}</dt>
      <dd className={code ? styles.code : undefined}>{children}</dd>
    </div>
  );
}

function NamedList({ items }: { items: Named[] }) {
  return (
    <ul className={styles.list}>
      {items.map((n) => (
        <li key={n.key}>
          <KeyLink named={n} />
        </li>
      ))}
    </ul>
  );
}
export function Overview({ o, show }: { o: GameObject; show: (view: ObjectPart) => void }) {
  const catalog = useCatalog();
  const parts: [ObjectPart, IconName, string, string][] = [
    ["interactions", "menu", "Interactions", `${o.interactions.length} in the pie menu`],
    ["code", "code", "Code", [count(o.trees.length, "private tree"), o.library?.name].filter(Boolean).join(", ")],
    ["tuning", "tune", "Tuning", count(o.constants.length, "constant table")],
    ["strings", "text", "Strings", firstNames(o.strings.map(tableName)) || "None"],
    ["files", "folder", "Files", count(o.files.length, "file")],
  ];
  return (
    <div className={styles.page}>
      <header className={styles.hero}>
        <Thumbnail objectKey={o.key} size={96} hideEmpty />
        <div className={styles.heroText}>
          <h2>{o.name ?? o.definition}</h2>
          {o.name_en && (
            <div className={styles.en} lang="en">
              {o.name_en}
            </div>
          )}
          {o.name && o.definition !== o.name && <div className={styles.sub}>{o.definition}</div>}
          {o.description && <p className={styles.desc}>{o.description}</p>}
        </div>
      </header>
      {o.shadowed_by && (
        <p className={styles.notice}>
          <Icon name="alert" size={14} />
          <span>
            Not in use. The game loads <KeyLink named={copyName(o.shadowed_by)} /> with the same GUID later.
          </span>
          <button type="button" className={styles.link} onClick={() => compare(o.key, o.shadowed_by!.key)}>
            Compare
          </button>
        </p>
      )}
      <Sect label="Catalog">
        <dl className={styles.facts}>
          <Fact term="Price">{money(o.price)}</Fact>
          <Fact term="Category">{categoryName(catalog.data, o.category)}</Fact>
          {o.ratings.map((r) => (
            <Fact key={r.need} term={needName(r.need)}>
              {r.value}
            </Fact>
          ))}
        </dl>
      </Sect>
      <Colours objectKey={o.key} />
      <Sect label="Identity">
        <dl className={styles.facts}>
          <Fact term="GUID" code>
            {hex(o.guid, 8)}
          </Fact>
          <Fact term="Group" code>
            {o.group}
          </Fact>
          <Fact term="Definition" code>
            {instanceHex(o.key)}
          </Fact>
          <Fact term="Library">
            {o.library ? (
              <button type="button" className={styles.link} onClick={() => show("code")}>
                {o.library.name ?? "Unnamed"}
              </button>
            ) : (
              <span className={styles.dim}>None</span>
            )}
          </Fact>
          {o.layer === "game" ? (
            <Fact term="Pack">{o.pack}</Fact>
          ) : (
            <Fact term="Mod">
              <ModLink path={o.package} />
            </Fact>
          )}
          {o.shadows.length > 0 && (
            <Fact term="Hides">
              {o.shadows.map((s, i) => (
                <span key={s.key}>
                  {i > 0 && ", "}
                  <KeyLink named={copyName(s)} />{" "}
                  <button type="button" className={styles.link} onClick={() => compare(s.key, o.key)}>
                    compare
                  </button>
                </span>
              ))}
            </Fact>
          )}
        </dl>
      </Sect>
      <Sect label="Parts">
        <div className={styles.parts}>
          {parts.map(([part, icon, name, summary]) => (
            <button key={part} type="button" className={styles.part} onClick={() => show(part)}>
              <Icon name={icon} size={16} />
              <span>
                <span>{name}</span>
                <small>{summary}</small>
              </span>
            </button>
          ))}
        </div>
      </Sect>
      {o.tiles.length > 0 && (
        <Sect label="Tiles">
          <NamedList items={o.tiles} />
        </Sect>
      )}
      {o.others.length > 0 && (
        <Sect label="Also in the group">
          <NamedList items={o.others} />
        </Sect>
      )}
      <Sect label="Overrides">
        <Overrides resourceKey={o.key} fields />
      </Sect>
    </div>
  );
}
