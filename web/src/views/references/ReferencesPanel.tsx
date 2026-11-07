// The bottom panel's References: what refers to the resource picked with X, and what it refers to. A row opens the
// resource it names; a call from a tree opens that tree with the calling node selected.
import type { IncomingRef } from "../../api/IncomingRef";
import type { OutgoingRef } from "../../api/OutgoingRef";
import { useReferences } from "../../lib/queries";
import { useReferenceTarget } from "../../lib/references";
import { selectOnOpen } from "../../lib/selection";
import { navigate } from "../../route";
import styles from "./ReferencesPanel.module.css";
import { hex, listCount, num } from "../../lib/format";
import { bareKey } from "../../lib/keys";
import { Note } from "../../ui/Note";
import { LinkButton } from "../../ui/LinkButton";
import { TypeName } from "../../ui/TypeName";

/** Where a reference is made, in words: a node for a call or a read, an interaction, a hook. */
function siteText(via: string, site: number, sub: number | null): string {
  const entry = sub === null ? "" : ` [${sub}]`;
  if (via === "call") return `call at node ${site}`;
  if (via === "const" || via === "strings") return `${via === "const" ? "constant" : "string"}${entry} at node ${site}`;
  if (via === "action" || via === "guard") return `${via} of interaction ${site}`;
  if (via.startsWith("hook")) return `${via} ${site}`;
  return via;
}

/** Opens the resource a reference is made from, at the calling node for a call from a tree. */
function open(r: IncomingRef) {
  if (r.via === "call" && r.key.startsWith("plumb:BHAV/")) selectOnOpen(r.key, [r.site]);
  navigate({ view: "resource", key: r.key });
}

function Incoming({ refs }: { refs: IncomingRef[] }) {
  return (
    <ul className={styles.rows}>
      {refs.map((r) => (
        <li key={`${r.key} ${r.via} ${r.site} ${r.sub}`}>
          <LinkButton onClick={() => open(r)}>{r.name ?? bareKey(r.key)}</LinkButton>
          <span className={styles.dim}>{siteText(r.via, r.site, r.sub)}</span>
          <span className={styles.where}>{r.layer === "game" ? r.pack : "User content"}</span>
        </li>
      ))}
    </ul>
  );
}

function Outgoing({ refs }: { refs: OutgoingRef[] }) {
  return (
    <ul className={styles.rows}>
      {refs.map((r, i) => (
        // The same target can be referred to from several sites; the order is the daemon's.
        // oxlint-disable-next-line react/no-array-index-key
        <li key={i}>
          {r.targets.length ? (
            r.targets.map((t) => (
              <LinkButton key={t.key} onClick={() => navigate({ view: "resource", key: t.key })}>
                {t.name ?? bareKey(t.key)}
              </LinkButton>
            ))
          ) : (
            <span className={styles.dim}>
              <TypeName name={r.type_name} /> {r.scope} {hex(r.instance, 1)}
            </span>
          )}
          <span className={styles.dim}>{siteText(r.via, r.site, r.sub)}</span>
          {r.depends_on_object && <span className={styles.where}>the running object's</span>}
        </li>
      ))}
    </ul>
  );
}

export function ReferencesPanel() {
  const key = useReferenceTarget((s) => s.key);
  const refs = useReferences(key);
  if (!key) return <Note className={styles.empty}>Press X on a name in the code to list its references.</Note>;
  if (refs.error)
    return (
      <Note kind="error" className={styles.empty}>
        {refs.error.message}
      </Note>
    );
  const r = refs.data;
  if (!r)
    return (
      <Note kind="loading" className={styles.empty}>
        Loading
      </Note>
    );
  const used = r.incoming.length + r.more_incoming;
  return (
    <div className={styles.panel}>
      <div className={styles.head}>
        <b>{r.name ?? bareKey(r.key)}</b>
        <span className={styles.dim}>{bareKey(r.key)}</span>
      </div>
      <section aria-label="Used by">
        <h4>Used by {num(used)}</h4>
        {r.incoming.length ? <Incoming refs={r.incoming} /> : <Note className={styles.empty}>Nothing</Note>}
        {r.more_incoming > 0 && (
          <Note className={styles.empty}>{listCount(r.incoming.length, r.incoming.length, used, "reference")}</Note>
        )}
      </section>
      <section aria-label="Uses">
        <h4>Uses {num(r.outgoing.length)}</h4>
        {r.outgoing.length ? <Outgoing refs={r.outgoing} /> : <Note className={styles.empty}>Nothing</Note>}
      </section>
    </div>
  );
}
