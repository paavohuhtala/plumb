// An object's page, as in mockup 03: an overview that reads like the catalog, then views of its interactions,
// code, tuning, strings and files. The view is part of the route, so back and forward step through them.
import { useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import type { Named } from "../../api/Named";
import type { Object as GameObject } from "../../api/Object";
import type { Table } from "../../api/Table";
import { catalogCrumbs, categoryName } from "../../lib/catalog";
import { useEditors } from "../../lib/editors";
import { useCatalog, useLibrary, useObject } from "../../lib/queries";
import { treeFor } from "../../lib/tree";
import { href, navigate, type ObjectPart, type Route } from "../../route";
import { Icon, type IconName } from "../../ui/Icon";
import { Label } from "../../ui/Label";
import { Thumbnail } from "../../ui/Thumbnail";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import { money, needName } from "../catalog/objects";
import { modName } from "../mods/mods";
import { Overrides } from "../overrides/Overrides";
import { Colours } from "./Colours";
import { advertShort, whoText } from "./interactions";
import { KeyLink, TreeLinkView, hex, instanceOf } from "./links";
import styles from "./ObjectPage.module.css";

type View = ObjectPart | "overview";

const VIEWS = [
  ["overview", "Overview"],
  ["interactions", "Interactions"],
  ["code", "Code"],
  ["tuning", "Tuning"],
  ["strings", "Strings"],
  ["files", "Files"],
] as const;

/** How many library trees the Code view lists before a button shows the rest. */
const LIBRARY_PREVIEW = 12;

const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

/** The mod package a user object comes from, opening its page in the Mods tab. */
export function ModLink({ path }: { path: string }) {
  return (
    <button type="button" className={styles.link} onClick={() => navigate({ view: "mods", path })}>
      {modName(path)}
    </button>
  );
}

/** Names for tables the game leaves unnamed, by resource type. */
const TABLE_KINDS: Record<string, string> = { CTSS: "Catalog", TTAs: "Pie menu", "STR#": "Strings", BCON: "Constants" };
const typeOf = (key: string) => key.replace(/^plumb:/, "").split("/")[0];
const tableName = (t: Table) => t.name ?? TABLE_KINDS[typeOf(t.key)] ?? typeOf(t.key);

/** Names in a short list: the first two, then how many more. */
const firstNames = (names: string[]) =>
  names.length > 2 ? `${names.slice(0, 2).join(", ")} and ${names.length - 2} more` : names.join(" and ");

/** Opens a diff of the object definition the game hides, `hidden`, against the one it uses, `used`. */
const compare = (hidden: string, used: string) => navigate({ view: "diff", a: hidden, b: used });

/** Another copy of the same GUID, by its key: it usually has the same name. */
const copyName = (n: Named): Named => ({ key: n.key, name: n.key.replace(/^plumb:/, "") });

/** The index of the row a click landed in, or -1. */
function rowOf(e: MouseEvent) {
  const tr = (e.target as HTMLElement).closest<HTMLElement>("tr[data-index]");
  return tr ? Number(tr.dataset.index) : -1;
}

function Sect({ label, children }: { label: string; children: ReactNode }) {
  return (
    <section className={styles.sect} aria-label={label}>
      <Label as="h3">{label}</Label>
      {children}
    </section>
  );
}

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

function Overview({ o, show }: { o: GameObject; show: (view: View) => void }) {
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
            {instanceOf(o.key)}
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

function Interactions({ o, tabId, route }: { o: GameObject; tabId: string; route: Route }) {
  const at = href(route);
  const pick = useEditors((s) => s.pick);
  const selected = useEditors((s) => {
    const p = s.picked;
    return p?.tabId === tabId && p.at === at && p.item.kind === "interaction" ? p.item.interaction.index : undefined;
  });
  const rows = o.interactions;
  const current = rows.findIndex((it) => it.index === selected);
  const rowId = (i: number) => `${tabId}-interaction-${i}`;

  const select = (i: number) => {
    const interaction = rows[i];
    if (!interaction) return;
    pick(tabId, route, { kind: "interaction", object: o, interaction });
    document.getElementById(rowId(i))?.scrollIntoView({ block: "nearest" });
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const moves: Record<string, number> = {
      ArrowDown: Math.min(rows.length - 1, current + 1),
      ArrowUp: Math.max(0, current - 1),
      Home: 0,
      End: rows.length - 1,
    };
    if (e.key in moves) {
      e.preventDefault();
      select(moves[e.key]);
    } else if (e.key === "Enter") {
      const tree = rows[current]?.action.tree;
      if (!tree) return;
      e.preventDefault();
      navigate({ view: "resource", key: treeFor(tree.key, o.group) });
    }
  };

  if (!rows.length) return <p className={styles.note}>No interactions.</p>;
  return (
    <table
      className={styles.table}
      role="grid"
      aria-label="Interactions"
      aria-activedescendant={current >= 0 ? rowId(current) : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onClick={(e) => select(rowOf(e))}
    >
      <thead>
        <tr>
          <th>Menu</th>
          <th>Who</th>
          <th>Advertises</th>
          <th className={styles.num}>Autonomy</th>
          <th>Action</th>
          <th>Guard</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((it, i) => (
          <tr key={it.index} id={rowId(i)} data-index={i} aria-selected={it.index === selected} className={styles.row}>
            <td title={it.menu_en ?? undefined}>{it.menu ?? <span className={styles.dim}>No menu text</span>}</td>
            <td>{whoText(it.who, it.flags) || <span className={styles.dim}>No one</span>}</td>
            <td>
              {it.adverts.length ? it.adverts.map(advertShort).join(", ") : <span className={styles.dim}>None</span>}
            </td>
            <td className={styles.num}>{it.autonomy}</td>
            <td>
              <TreeLinkView link={it.action} owner={o.group} />
            </td>
            <td>
              <TreeLinkView link={it.guard} owner={o.group} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Trees by instance; `owner` is the group of the object they are opened for. */
function TreeTable({ trees, owner }: { trees: Named[]; owner?: string }) {
  return (
    <table className={styles.table}>
      <tbody>
        {trees.map((t) => (
          <tr key={t.key}>
            <td className={`${styles.code} ${styles.instance}`}>{instanceOf(t.key)}</td>
            <td>
              <KeyLink named={owner ? { ...t, key: treeFor(t.key, owner) } : t} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Code({ o }: { o: GameObject }) {
  const library = useLibrary(o.library?.group ?? "", o.library !== null);
  const [all, setAll] = useState(false);
  const trees = library.data?.trees ?? [];
  const shown = all ? trees : trees.slice(0, LIBRARY_PREVIEW);
  return (
    <div className={styles.page}>
      {o.events.length > 0 && (
        <Sect label="Entry points">
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Event</th>
                <th>Action</th>
                <th>Guard</th>
              </tr>
            </thead>
            <tbody>
              {o.events.map((e) => (
                <tr key={e.index}>
                  <td>{e.event}</td>
                  <td>
                    <TreeLinkView link={e.action} owner={o.group} />
                  </td>
                  <td>
                    {e.guard ? (
                      <TreeLinkView link={e.guard} owner={o.group} />
                    ) : (
                      <span className={styles.dim}>None</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Sect>
      )}
      <Sect label="Private trees">
        {o.trees.length ? <TreeTable trees={o.trees} /> : <p className={styles.dim}>None</p>}
      </Sect>
      {o.library && (
        <Sect label="Library">
          <div className={styles.bhead}>
            <b>{o.library.name ?? "Unnamed library"}</b>
            <small>
              {count(o.library.trees, "tree")}, shared by {count(o.library.users, "group")}
            </small>
          </div>
          {library.error && <p className={styles.error}>{library.error.message}</p>}
          {shown.length > 0 && <TreeTable trees={shown} owner={o.group} />}
          {shown.length < trees.length && (
            <button type="button" className={styles.more} onClick={() => setAll(true)}>
              {trees.length - shown.length} more
            </button>
          )}
        </Sect>
      )}
    </div>
  );
}

function Tables({ tables, unit, none }: { tables: Table[]; unit: string; none: string }) {
  if (!tables.length) return <p className={styles.note}>{none}</p>;
  return (
    <div className={styles.page}>
      <table className={styles.table}>
        <thead>
          <tr>
            <th>Table</th>
            <th>Instance</th>
            <th className={styles.num}>{unit}</th>
          </tr>
        </thead>
        <tbody>
          {tables.map((t) => (
            <tr key={t.key}>
              <td>
                <KeyLink named={{ key: t.key, name: tableName(t) }} />
              </td>
              <td className={styles.code}>{instanceOf(t.key)}</td>
              <td className={styles.num}>{t.count}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Files({ files }: { files: Named[] }) {
  if (!files.length) return <p className={styles.note}>No files.</p>;
  return (
    <div className={styles.page}>
      <table className={styles.table}>
        <thead>
          <tr>
            <th>Type</th>
            <th>Instance</th>
            <th>Name</th>
          </tr>
        </thead>
        <tbody>
          {files.map((f) => (
            <tr key={f.key}>
              <td>
                <KeyLink named={{ key: f.key, name: typeOf(f.key) }} />
              </td>
              <td className={styles.code}>{instanceOf(f.key)}</td>
              <td>{f.name ?? <span className={styles.dim}>Unnamed</span>}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function ObjectPage({ tabId, uri, part }: { tabId: string; uri: string; part?: ObjectPart }) {
  const object = useObject(uri);
  const catalog = useCatalog();
  const o = object.data;
  const view: View = part ?? "overview";
  const route: Route = part ? { view: "resource", key: uri, part } : { view: "resource", key: uri };
  const show = (v: View) =>
    navigate(v === "overview" ? { view: "resource", key: uri } : { view: "resource", key: uri, part: v });

  return (
    <div className={styles.view}>
      <LocationBar
        crumbs={[...catalogCrumbs(catalog.data, o?.category ?? ""), { name: o?.name ?? o?.definition ?? "" }]}
      >
        <Segmented label="View" options={VIEWS} value={view} onChange={show} />
      </LocationBar>
      <div className={styles.scroller}>
        {object.isPending && <p className={styles.note}>Loading</p>}
        {object.error && <p className={styles.error}>{object.error.message}</p>}
        {o && view === "overview" && <Overview o={o} show={show} />}
        {o && view === "interactions" && <Interactions o={o} tabId={tabId} route={route} />}
        {o && view === "code" && <Code o={o} />}
        {o && view === "tuning" && <Tables tables={o.constants} unit="Values" none="No constant tables." />}
        {o && view === "strings" && <Tables tables={o.strings} unit="Strings" none="No string tables." />}
        {o && view === "files" && <Files files={o.files} />}
      </div>
    </div>
  );
}
