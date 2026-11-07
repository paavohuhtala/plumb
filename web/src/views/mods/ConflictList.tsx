// The resources installed mods collide on, as the game loads them: the copy that loads last is used and the others
// are overridden. Conflicts, whose copies differ, are grouped by the mods involved, each group with the categories of
// its conflicts and its resources a click away; a group that is one mod patching another reads as intended.
// Duplicates, whose copies are identical, change nothing and wait in their own section until asked for.
import { useState } from "react";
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
import { categoryCounts, categoryName, groupLabel, modsLabel, patchText } from "./conflicts";
import styles from "./ModsPage.module.css";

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

/** Resources with the mod whose copy the game uses and those it overrides; conflicts also carry a category and a
 *  way to compare the copies. */
function Resources({
  items,
  nameOf,
  label,
  conflicts,
}: {
  items: Conflict[];
  nameOf: (p: string) => string;
  label: string;
  conflicts: boolean;
}) {
  return (
    <table className={`${styles.table} ${styles.aligned}`} aria-label={label}>
      <colgroup>
        <col />
        <col style={{ width: 70 }} />
        {conflicts && <col style={{ width: 90 }} />}
        <col style={{ width: 160 }} />
        <col style={{ width: 240 }} />
        {conflicts && <col style={{ width: 90 }} />}
      </colgroup>
      <thead>
        <tr>
          <th>Resource</th>
          <th>Type</th>
          {conflicts && <th>Category</th>}
          <th title="The copy the game loads; it loads last.">Used</th>
          <th>Overridden</th>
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
              <td className={styles.type}>{k.type_name}</td>
              {conflicts && <td className={styles.dim}>{categoryName(k.category)}</td>}
              <td>{winner && <ModLinks packages={[winner.package]} nameOf={nameOf} />}</td>
              <td>
                <Overridden packages={overridden.map((o) => o.package)} nameOf={nameOf} />
              </td>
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
  alike,
}: {
  group: ConflictGroup;
  nameOf: (p: string) => string;
  open: boolean;
  /** Another group has the same name, so the mods are named beside it. */
  alike: boolean;
}) {
  const [open, setOpen] = useState(initiallyOpen);
  const label = groupLabel(group, nameOf);
  const [only] = group.items;
  const patch = group.patch;
  return (
    <div className={styles.group} data-patch={patch ? (patch.applies ? "applies" : "inert") : undefined}>
      <button type="button" className={styles.groupHead} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className={styles.twisty} aria-hidden="true">
          {open ? "▾" : "▸"}
        </span>
        <span className={styles.groupTitle}>{label}</span>
        {alike && group.folder && <span className={styles.dim}>{modsLabel(group, nameOf)}</span>}
        <span className={styles.dim}>
          {group.items.length === 1
            ? `1 resource, ${only.name ?? bareKey(only.key)}`
            : count(group.items.length, "resource")}
        </span>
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
      {open && <Resources items={group.items} nameOf={nameOf} label={`Conflicts of ${label}`} conflicts />}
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
          <p className={styles.explain}>Every mod carries the same copy, so which one is used makes no difference.</p>
          <QueryState query={duplicates} loading="Reading duplicates" className={styles.note} />
          {items.length > 0 && (
            <Resources items={items} nameOf={nameOf} label="Harmless duplicates" conflicts={false} />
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

export function ConflictList({ nameOf }: { nameOf: (path: string) => string }) {
  const groups = useConflictGroups();
  if (groups.isPending || groups.error)
    return <QueryState query={groups} loading="Reading every mod" className={styles.note} />;
  const { groups: list, duplicates } = groups.data;
  const conflicts = list.reduce((n, g) => n + g.items.length, 0);
  const labels = list.map((g) => groupLabel(g, nameOf));
  return (
    <>
      <div className={styles.controls}>
        <b>{count(conflicts, "conflict")}</b>
        <span className={styles.dim}>{count(duplicates, "harmless duplicate")}</span>
        <button type="button" className={styles.help} aria-label="About mod conflicts" onClick={openConflictsDoc}>
          ?
        </button>
      </div>
      <p className={styles.explain}>Mods that carry the same resource. The game uses the copy that loads last.</p>
      {list.length === 0 && <Note className={styles.note}>No mods conflict.</Note>}
      {list.map((g, i) => (
        <Group
          key={`${g.packages.length}:${g.packages[0]}:${g.items[0]?.key}`}
          group={g}
          nameOf={nameOf}
          open={list.length === 1}
          alike={labels.indexOf(labels[i]) !== i || labels.lastIndexOf(labels[i]) !== i}
        />
      ))}
      {duplicates > 0 && <Duplicates total={duplicates} nameOf={nameOf} />}
    </>
  );
}
