// The resources installed mods collide on, as the game loads them: the copy that loads last is used and the others
// are overridden. Conflicts, whose copies differ, are grouped by the mods involved, each group with the categories of
// its conflicts and its resources a click away; a group that is one mod patching another reads as intended.
// Duplicates, whose copies are identical, change nothing and wait in their own section until asked for.
import { useEffect, useRef, useState } from "react";
import type { Conflict } from "../../api/Conflict";
import type { ConflictGroup } from "../../api/ConflictGroup";
import { count, num } from "../../lib/format";
import { bareKey } from "../../lib/keys";
import { useConflictGroups, useDuplicates } from "../../lib/queries";
import { navigate } from "../../route";
import { Icon } from "../../ui/Icon";
import { LinkButton } from "../../ui/LinkButton";
import { Note, QueryState } from "../../ui/Note";
import { compareRoute } from "../diff/side";
import {
  categoryCounts,
  categoryName,
  conflictsText,
  groupId,
  groupLabel,
  modsLabel,
  patchesText,
  patchText,
  resourcesText,
  tally,
} from "./conflicts";
import styles from "./ModsPage.module.css";
import { TypeName } from "../../ui/TypeName";

/** How many of the mods whose copies are overridden a row names before "and N more" expands the rest. */
const OVERRIDDEN_SHOWN = 3;

export const openConflictsDoc = () => navigate({ view: "docs", page: "mod-conflicts" });

function ModLinks({ packages, nameOf }: { packages: string[]; nameOf: (p: string) => string }) {
  return packages.map((p, i) => (
    <span key={p}>
      {i > 0 && ", "}
      <button type="button" className={styles.name} onClick={() => navigate({ view: "mods", path: p })}>
        {nameOf(p)}
      </button>
    </span>
  ));
}

/** The mods whose copies lose, the first few and a button that shows the rest in place. */
function Overridden({ packages, nameOf }: { packages: string[]; nameOf: (p: string) => string }) {
  const [all, setAll] = useState(false);
  const shown = all ? packages : packages.slice(0, OVERRIDDEN_SHOWN);
  return (
    // The whole list of a big group scrolls in its cell instead of stretching the table.
    <div className={all ? styles.allOverridden : undefined}>
      <ModLinks packages={shown} nameOf={nameOf} />
      {!all && packages.length > OVERRIDDEN_SHOWN && (
        <>
          {" "}
          <LinkButton className={styles.link} onClick={() => setAll(true)}>
            and {num(packages.length - OVERRIDDEN_SHOWN)} more
          </LinkButton>
        </>
      )}
    </div>
  );
}

/** The mods of every resource in a group, once: the copy the game uses, and those it overrides. */
function ModSets({ item, nameOf }: { item: Conflict; nameOf: (p: string) => string }) {
  const [winner, ...overridden] = item.copies;
  return (
    <dl className={styles.sets}>
      <dt title="The copy the game loads; it loads last.">Used</dt>
      <dd>{winner && <ModLinks packages={[winner.package]} nameOf={nameOf} />}</dd>
      <dt>Overridden</dt>
      <dd>
        <Overridden packages={overridden.map((o) => o.package)} nameOf={nameOf} />
      </dd>
    </dl>
  );
}

/** The mods behind each copy, in load order: what tells whether two resources are in the same mods. */
const modsOf = (k: Conflict) => k.copies.map((c) => c.package).join("|");

/** Resources, each with its type; conflicts also have a category and a way to compare the copies. The mods whose
 *  copies are used and overridden are a column of each row, unless `mods` is off because the group shows them once. */
function Resources({
  items,
  nameOf,
  label,
  conflicts,
  mods,
}: {
  items: Conflict[];
  nameOf: (p: string) => string;
  label: string;
  conflicts: boolean;
  mods: boolean;
}) {
  return (
    <table className={`${styles.table} ${styles.aligned}`} aria-label={label}>
      <colgroup>
        <col />
        <col style={{ width: 70 }} />
        {conflicts && <col style={{ width: 90 }} />}
        {mods && <col style={{ width: 160 }} />}
        {mods && <col style={{ width: 240 }} />}
        {conflicts && <col style={{ width: 90 }} />}
      </colgroup>
      <thead>
        <tr>
          <th>Resource</th>
          <th>Type</th>
          {conflicts && <th>Category</th>}
          {mods && <th title="The copy the game loads; it loads last.">Used</th>}
          {mods && <th>Overridden</th>}
          {conflicts && <th aria-label="Compare" />}
        </tr>
      </thead>
      <tbody>
        {items.map((k) => {
          // Copies are in use order: the one the game loads, then those it overrides.
          const [winner, ...overridden] = k.copies;
          const compare = conflicts ? compareRoute(k.key, overridden[0]?.hash, winner?.hash) : null;
          return (
            <tr key={k.key} data-harmless={!conflicts || undefined}>
              <td>
                <button
                  type="button"
                  className={styles.name}
                  title={k.key}
                  onClick={() => navigate({ view: "resource", key: k.key })}
                >
                  {k.name ?? bareKey(k.key)}
                </button>
                {k.overrides_game && <div className={styles.folder}>Replaces a game resource</div>}
              </td>
              <td className={styles.type}>
                <TypeName name={k.type_name} />
              </td>
              {conflicts && <td className={styles.dim}>{categoryName(k.category)}</td>}
              {mods && <td>{winner && <ModLinks packages={[winner.package]} nameOf={nameOf} />}</td>}
              {mods && (
                <td>
                  <Overridden packages={overridden.map((o) => o.package)} nameOf={nameOf} />
                </td>
              )}
              {conflicts && (
                <td className={styles.act}>
                  {compare && (
                    <LinkButton className={styles.link} onClick={() => navigate(compare)}>
                      Compare
                    </LinkButton>
                  )}
                </td>
              )}
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function Group({
  group,
  nameOf,
  open: initiallyOpen,
  focused,
  alike,
}: {
  group: ConflictGroup;
  nameOf: (p: string) => string;
  open: boolean;
  /** The route points at this group: it starts open and comes into view. The list keys a group by this, so a new
   *  focus remounts it. */
  focused: boolean;
  /** Another group has the same name, so the mods are named beside it. */
  alike: boolean;
}) {
  const [open, setOpen] = useState(initiallyOpen || focused);
  const head = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (focused) head.current?.scrollIntoView({ block: "nearest" });
  }, [focused]);
  const label = groupLabel(group, nameOf);
  const patch = group.patch;
  // A group is one set of mods, so the copy used is the same on every row; if some row differs, rows say it.
  const uniform = group.items.length > 0 && group.items.every((k) => modsOf(k) === modsOf(group.items[0]));
  return (
    <div ref={head} className={styles.group} data-patch={patch ? (patch.applies ? "applies" : "inert") : undefined}>
      <button type="button" className={styles.groupHead} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className={styles.twisty} aria-hidden="true">
          {open ? "▾" : "▸"}
        </span>
        <span className={styles.groupTitle}>{label}</span>
        {alike && group.folder && <span className={styles.dim}>{modsLabel(group, nameOf)}</span>}
        <span className={styles.dim}>{resourcesText(group)}</span>
        <span className={styles.cats}>
          {categoryCounts(group.items).map(([c, n]) => (
            <span key={c} data-severe={c === "behaviour" || undefined}>
              {categoryName(c)} {num(n)}
            </span>
          ))}
        </span>
      </button>
      {patch && (
        <p className={styles.patch} title={patch.signals.join("\n") || undefined}>
          <Icon name={patch.applies ? "check" : "alert"} size={14} />
          {patchText(patch, nameOf)}
        </p>
      )}
      {open && uniform && <ModSets item={group.items[0]} nameOf={nameOf} />}
      {open && (
        <Resources
          items={group.items}
          nameOf={nameOf}
          // A patch's overrides are intended, so its resources aren't called conflicts.
          label={`${patch ? "Resources" : "Conflicts"} of ${label}`}
          conflicts
          mods={!uniform}
        />
      )}
    </div>
  );
}

/** Resources with identical copies, fetched a page at a time once the section is opened. */
function Duplicates({ total, nameOf }: { total: number; nameOf: (p: string) => string }) {
  const [open, setOpen] = useState(false);
  const duplicates = useDuplicates(open);
  const items = duplicates.data?.pages.flatMap((p) => p.items) ?? [];
  return (
    <div className={styles.group}>
      <button type="button" className={styles.groupHead} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className={styles.twisty} aria-hidden="true">
          {open ? "▾" : "▸"}
        </span>
        <span className={styles.groupTitle}>Harmless duplicates ({num(total)})</span>
      </button>
      {open && (
        <>
          <p className={styles.explain}>Every mod has the same copy, so which one is used makes no difference.</p>
          <QueryState query={duplicates} loading="Reading duplicates" className={styles.note} />
          {items.length > 0 && (
            <Resources items={items} nameOf={nameOf} label="Harmless duplicates" conflicts={false} mods />
          )}
          {duplicates.hasNextPage && (
            <p className={styles.explain}>
              <LinkButton className={styles.link} onClick={() => void duplicates.fetchNextPage()}>
                {duplicates.isFetchingNextPage ? "Loading" : "Load more"}
              </LinkButton>{" "}
              <span className={styles.dim}>
                {num(items.length)} of {num(total)}
              </span>
            </p>
          )}
        </>
      )}
    </div>
  );
}

export function ConflictList({ nameOf, group }: { nameOf: (path: string) => string; group?: string }) {
  const groups = useConflictGroups();
  if (groups.isPending || groups.error)
    return <QueryState query={groups} loading="Reading every mod" className={styles.note} />;
  const { groups: list, duplicates } = groups.data;
  const t = tally(list);
  const patches = patchesText(t);
  const labels = list.map((g) => groupLabel(g, nameOf));
  return (
    <>
      <div className={styles.controls}>
        <b>{conflictsText(t)}</b>
        {patches && <span className={t.inert ? undefined : styles.dim}>{patches}</span>}
        <span className={styles.dim}>{count(duplicates, "harmless duplicate")}</span>
        <button type="button" className={styles.help} aria-label="About mod conflicts" onClick={openConflictsDoc}>
          ?
        </button>
      </div>
      <p className={styles.explain}>
        Mods that contain resources with the same key. The game uses the copy that loads last.
      </p>
      {list.length === 0 && <Note className={styles.note}>No mods conflict.</Note>}
      {list.map((g, i) => (
        <Group
          key={`${groupId(g)}${groupId(g) === group ? " focused" : ""}`}
          group={g}
          nameOf={nameOf}
          open={list.length === 1}
          focused={groupId(g) === group}
          alike={labels.indexOf(labels[i]) !== i || labels.lastIndexOf(labels[i]) !== i}
        />
      ))}
      {duplicates > 0 && <Duplicates total={duplicates} nameOf={nameOf} />}
    </>
  );
}
