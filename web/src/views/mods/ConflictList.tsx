// The resources installed mods collide on, as the game loads them: the copy that loads last is used and the others
// are overridden. Conflicts, whose copies differ, are grouped by the mods involved, each group with the categories of
// its conflicts and its resources a click away; a group that is one mod patching another reads as intended.
// Duplicates, whose copies are identical, change nothing and wait in their own section until asked for.
import { useEffect, useRef, useState } from "react";
import { Menu } from "@base-ui/react/menu";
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
  splitCopies,
  tally,
  versionLabel,
  type Version,
} from "./conflicts";
import menuStyles from "../../ui/Menu.module.css";
import styles from "./ModsPage.module.css";
import { TypeName } from "../../ui/TypeName";
import { ShowMore } from "../../ui/ShowMore";
import { DataTable, type Column } from "../../ui/DataTable";

/** How many of the mods whose copies are overridden a row names before "and N more" expands the rest. */
const OVERRIDDEN_SHOWN = 3;

export const openConflictsDoc = () => navigate({ view: "docs", page: "mod-conflicts" });

function ModLinks({ packages, nameOf }: { packages: string[]; nameOf: (p: string) => string }) {
  return packages.map((p, i) => (
    <span key={p}>
      {i > 0 && ", "}
      <button
        type="button"
        className={styles.name}
        onClick={() => navigate({ view: "package", path: p, tab: "conflicts" })}
      >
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
          <ShowMore
            inline
            count={packages.length - OVERRIDDEN_SHOWN}
            onShow={() => setAll(true)}
            className={styles.link}
          />
        </>
      )}
    </div>
  );
}

/** The mods of every resource in a group, once: the copy the game uses, the mods whose copy is the same, and those
 *  whose copy loses. */
function ModSets({ item, nameOf }: { item: Conflict; nameOf: (p: string) => string }) {
  const { used, same, overridden } = splitCopies(item.copies);
  return (
    <dl className={styles.sets}>
      <dt title="The copy the game loads; it loads last.">Used</dt>
      <dd>{used && <ModLinks packages={[used.package]} nameOf={nameOf} />}</dd>
      {same.length > 0 && (
        <>
          <dt>Same copy as used</dt>
          <dd>
            <Overridden packages={same} nameOf={nameOf} />
          </dd>
        </>
      )}
      {overridden.length > 0 && (
        <>
          <dt>Overridden</dt>
          <dd>
            <Overridden packages={overridden} nameOf={nameOf} />
          </dd>
        </>
      )}
    </dl>
  );
}

/** The mods behind each copy, and which of them hold the copy in use: what tells whether two resources are in the
 *  same mods in the same way. */
function modsOf(k: Conflict): string {
  const { used, same, overridden } = splitCopies(k.copies);
  return [used?.package, same.join("|"), overridden.join("|")].join("/");
}

/** A resource's copies by mod: the mods whose copy loses, and under it those whose copy is the same as the one in
 *  use, which overriding changes nothing about. */
function CopyMods({ item, nameOf }: { item: Conflict; nameOf: (p: string) => string }) {
  const { same, overridden } = splitCopies(item.copies);
  return (
    <>
      {overridden.length > 0 && <Overridden packages={overridden} nameOf={nameOf} />}
      {same.length > 0 && (
        <div className={styles.dim}>
          Same as used: <Overridden packages={same} nameOf={nameOf} />
        </div>
      )}
    </>
  );
}

/** The way to compare a resource's copy in use with one that loses: a link for a single other content, else a menu
 *  of the distinct contents, each by the mods that have it. */
function CompareWith({ item, nameOf }: { item: Conflict; nameOf: (p: string) => string }) {
  const { used, versions } = splitCopies(item.copies);
  const to = (v: Version) => compareRoute(item.key, v.hash, used?.hash);
  if (versions.length === 0) return null;
  if (versions.length === 1) {
    const route = to(versions[0]);
    return (
      route && (
        <LinkButton className={styles.link} onClick={() => navigate(route)}>
          Compare
        </LinkButton>
      )
    );
  }
  return (
    <Menu.Root>
      <Menu.Trigger className={`${menuStyles.trigger} ${styles.link}`}>Compare with…</Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="end" sideOffset={4} className={menuStyles.positioner}>
          <Menu.Popup className={menuStyles.popup}>
            {versions.map((v) => (
              <Menu.Item
                key={v.hash}
                className={menuStyles.item}
                onClick={() => {
                  const route = to(v);
                  if (route) navigate(route);
                }}
              >
                {versionLabel(v, nameOf)}
              </Menu.Item>
            ))}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

function resourceColumns({
  nameOf,
  conflicts,
  mods,
}: {
  nameOf: (p: string) => string;
  conflicts: boolean;
  mods: boolean;
}): Column<Conflict>[] {
  const columns: Column<Conflict>[] = [
    {
      id: "resource",
      header: "Resource",
      cell: (k) => (
        <>
          <button
            type="button"
            className={styles.name}
            title={k.key}
            onClick={() => navigate({ view: "resource", key: k.key })}
          >
            {k.name ?? bareKey(k.key)}
          </button>
          {k.overrides_game && <div className={styles.folder}>Replaces a game resource</div>}
        </>
      ),
    },
    {
      id: "type",
      header: "Type",
      width: 70,
      className: styles.type,
      cell: (k) => <TypeName name={k.type_name} />,
    },
  ];
  if (conflicts)
    columns.push({
      id: "category",
      header: "Category",
      width: 90,
      className: styles.dim,
      cell: (k) => categoryName(k.category),
    });
  if (mods)
    columns.push(
      {
        id: "used",
        header: "Used",
        title: "The copy the game loads; it loads last.",
        width: 160,
        // Copies are in use order: the one the game loads, then the others.
        cell: (k) => k.copies[0] && <ModLinks packages={[k.copies[0].package]} nameOf={nameOf} />,
      },
      {
        id: "overridden",
        header: "Overridden",
        width: 240,
        cell: (k) =>
          conflicts ? (
            <CopyMods item={k} nameOf={nameOf} />
          ) : (
            <Overridden packages={k.copies.slice(1).map((o) => o.package)} nameOf={nameOf} />
          ),
      },
    );
  if (conflicts)
    columns.push({
      id: "compare",
      ariaLabel: "Compare",
      width: 90,
      className: styles.act,
      cell: (k) => <CompareWith item={k} nameOf={nameOf} />,
    });
  return columns;
}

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
  const columns = resourceColumns({ nameOf, conflicts, mods });
  return (
    <DataTable
      label={label}
      rows={items}
      columns={columns}
      rowKey={(k) => k.key}
      rowHeight={40}
      maxHeight={520}
      wrap
      rowProps={() => ({ "data-harmless": !conflicts || undefined })}
    />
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
