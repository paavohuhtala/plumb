// One mod, as parts of its package page: what it adds and puts over the game (the overview), and what it shares
// with other mods (its conflicts), each key with the copy the game uses.
import { ObjectMark } from "../../ui/ObjectMark";
import { useState } from "react";
import type { ModKey } from "../../api/ModKey";
import type { ModPackage } from "../../api/ModPackage";
import { useModDetail } from "../../lib/queries";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import { keyStatus, sharedText } from "./mods";
import styles from "./ModsPage.module.css";
import { bareKey } from "../../lib/keys";
import { count, num } from "../../lib/format";
import { compareRoute } from "../diff/side";
import { Note } from "../../ui/Note";
import { DataTable, type Column } from "../../ui/DataTable";
import { LinkButton } from "../../ui/LinkButton";
import { openConflictsDoc } from "./ConflictList";
import { TypeName } from "../../ui/TypeName";
import { ShowMore } from "../../ui/ShowMore";

const openMod = (path: string) => navigate({ view: "package", path, tab: "conflicts" });

function keyColumns(title: string, nameOf: (p: string) => string): Column<ModKey>[] {
  return [
    {
      id: "resource",
      header: "Resource",
      cell: (k) => (
        <span className={styles.named}>
          {k.type_name === "OBJD" && <ObjectMark objectKey={k.key} size={20} />}
          <button type="button" className={styles.name} onClick={() => navigate({ view: "resource", key: k.key })}>
            {k.name ?? bareKey(k.key)}
          </button>
        </span>
      ),
    },
    {
      id: "type",
      header: "Type",
      width: 96,
      drop: 1,
      className: styles.type,
      cell: (k) => <TypeName name={k.type_name} />,
    },
    {
      id: "status",
      header: "Copy in use",
      width: 280,
      className: styles.dim,
      cell: (k) => (title === "Adds" ? "" : keyStatus(k, nameOf)),
    },
    {
      id: "compare",
      ariaLabel: "Compare",
      width: 90,
      className: styles.act,
      cell: (k) => {
        const compare = k.same_as_beneath ? null : compareRoute(k.key, k.beneath?.hash, k.hash);
        return (
          compare && (
            <LinkButton className={styles.link} onClick={() => navigate(compare)}>
              Compare
            </LinkButton>
          )
        );
      },
    },
  ];
}

function Keys({
  title,
  keys,
  more,
  identical,
  nameOf,
}: {
  title: string;
  keys: ModKey[];
  /** Keys the daemon left out of `keys`, the ones that differ from the copy beneath coming first. */
  more: number;
  /** Keys of the whole list, shown or not, identical to the copy beneath. */
  identical: number;
  nameOf: (p: string) => string;
}) {
  // Keys identical to the copy beneath change nothing; they show on request where there are any.
  const [differsOnly, setDiffersOnly] = useState(true);
  const shown = differsOnly ? keys.filter((k) => !k.same_as_beneath) : keys;
  if (!keys.length) return null;
  // What the whole list holds, which the keys received may be only the start of.
  const total = keys.length + more;
  const wanted = differsOnly ? total - identical : total;
  const cutOff = wanted > shown.length;
  const columns = keyColumns(title, nameOf);
  return (
    <section className={styles.sect} aria-label={title}>
      <div className={styles.sectHead}>
        <Label as="h3">{title}</Label>
        {title === "Shared with other mods" && (
          <LinkButton className={styles.link} onClick={openConflictsDoc}>
            About conflicts
          </LinkButton>
        )}
        {identical > 0 && (
          <label className={styles.check}>
            <input type="checkbox" checked={!differsOnly} onChange={(e) => setDiffersOnly(!e.target.checked)} />
            Show {num(identical)} identical to the copy beneath
          </label>
        )}
      </div>
      {wanted === 0 && <p className={styles.dim}>Every copy is identical to the one beneath.</p>}
      {shown.length > 0 && (
        <DataTable
          label={title}
          rows={shown}
          columns={columns}
          rowKey={(k) => k.key}
          rowHeight={32}
          maxHeight={480}
          wrap
          rowProps={(k) => ({ "data-harmless": k.same_as_beneath || undefined })}
        />
      )}
      {cutOff && (
        <p className={styles.dim}>
          First {num(shown.length)} of {num(wanted)}
        </p>
      )}
    </section>
  );
}

/** How many of the mods a package shares keys with show before a button shows the rest. */
const WITH_SHOWN = 10;

/** What a mod does: its counts, its types, and the keys it puts over the game's and adds. */
export function ModOverview({ mod, nameOf }: { mod: ModPackage; nameOf: (p: string) => string }) {
  const detail = useModDetail(mod.path);
  const d = detail.data;
  return (
    <div className={styles.detail}>
      <dl className={styles.facts}>
        <div>
          <dt>Resources</dt>
          <dd>{num(mod.entries)}</dd>
        </div>
        <div>
          <dt>Adds</dt>
          <dd>{num(mod.adds)}</dd>
        </div>
        <div>
          <dt>Over the game</dt>
          <dd>{num(mod.overrides_game)}</dd>
        </div>
        <div>
          <dt>Shared with mods</dt>
          <dd>
            {mod.conflicts ? sharedText(mod) : "None"}
            {mod.conflicts > 0 && <span className={styles.dim}>, wins {num(mod.wins)}</span>}
          </dd>
        </div>
      </dl>
      {d && d.types.length > 0 && (
        <p className={styles.types}>
          {d.types.map((t, i) => (
            <span key={t.type_name}>
              {i > 0 && ", "}
              <TypeName name={t.type_name} /> {num(t.count)}
            </span>
          ))}
        </p>
      )}
      {detail.error && (
        <Note kind="error" className={styles.note}>
          {detail.error.message}
        </Note>
      )}
      {d && (
        <>
          <Keys
            title="Over the game"
            keys={d.overrides_game}
            more={d.more.overrides_game}
            identical={d.identical.overrides_game}
            nameOf={nameOf}
          />
          <Keys title="Adds" keys={d.adds} more={d.more.adds} identical={d.identical.adds} nameOf={nameOf} />
        </>
      )}
    </div>
  );
}

/** Where a mod meets other mods: the mods it shares keys with, and each shared key with the copy the game uses. */
export function ModConflicts({ mod, nameOf }: { mod: ModPackage; nameOf: (p: string) => string }) {
  const detail = useModDetail(mod.path);
  const d = detail.data;
  const [allWith, setAllWith] = useState(false);
  const withMods = d?.with ?? [];
  const withShown = allWith ? withMods : withMods.slice(0, WITH_SHOWN);
  return (
    <div className={styles.detail}>
      {mod.conflicts === 0 && <p className={styles.dim}>Shares no keys with other mods.</p>}
      {withMods.length > 0 && (
        <section className={styles.sect} aria-label="Shares keys with">
          <Label as="h3">Shares keys with</Label>
          <ul className={styles.with}>
            {withShown.map((w) => (
              <li key={w.path}>
                <button type="button" className={styles.name} onClick={() => openMod(w.path)}>
                  {nameOf(w.path)}
                </button>
                <span className={styles.dim}>
                  {count(w.keys, "key")}, wins {num(w.wins)}
                </span>
              </li>
            ))}
          </ul>
          {withShown.length < withMods.length && (
            <ShowMore
              count={withMods.length - withShown.length}
              onShow={() => setAllWith(true)}
              className={styles.more}
            />
          )}
        </section>
      )}
      {detail.error && (
        <Note kind="error" className={styles.note}>
          {detail.error.message}
        </Note>
      )}
      {d && (
        <Keys
          title="Shared with other mods"
          keys={d.conflicts}
          more={d.more.conflicts}
          identical={d.identical.conflicts}
          nameOf={nameOf}
        />
      )}
    </div>
  );
}
