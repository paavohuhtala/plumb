// The inspector beside an object page: the object, or the interaction picked in its Interactions view.
import type { Interaction } from "../../api/Interaction";
import type { Object as GameObject } from "../../api/Object";
import { useObject } from "../../lib/queries";
import type { ObjectPart } from "../../route";
import { money } from "../catalog/objects";
import { advertLong, otherFlags, whoText } from "./interactions";
import { hex } from "../../lib/format";
import { TreeLinkView } from "../../ui/KeyLink";
import { ModLink } from "./ModLink";
import styles from "../../ui/Inspector.module.css";

export function ObjectPageInspector({ uri, part }: { uri: string; part?: ObjectPart }) {
  const o = useObject(uri).data;
  if (!o) return null;
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{o.name ?? o.definition}</h3>
        <div className={styles.sub}>Object</div>
      </div>
      <dl className={styles.props}>
        {(o.name_en || o.description_en) && (
          <>
            <dt>English</dt>
            <dd lang="en" className={styles.text}>
              {[o.name_en, o.description_en].filter(Boolean).join("\n")}
            </dd>
          </>
        )}
        <dt>GUID</dt>
        <dd className={styles.code}>{hex(o.guid, 8)}</dd>
        <dt>Group</dt>
        <dd className={styles.code}>{o.group}</dd>
        {o.library && (
          <>
            <dt>Library</dt>
            <dd>{o.library.name ?? "Unnamed"}</dd>
          </>
        )}
        <dt>{o.layer === "game" ? "Pack" : "Mod"}</dt>
        <dd>{o.layer === "game" ? o.pack : <ModLink path={o.package} />}</dd>
        <dt>Price</dt>
        <dd>{money(o.price)}</dd>
      </dl>
      {part === "interactions" && o.interactions.length > 0 && <p className={styles.sub}>Select an interaction.</p>}
    </div>
  );
}

export function InteractionInspector({ object: o, interaction: it }: { object: GameObject; interaction: Interaction }) {
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{it.menu ?? "No menu text"}</h3>
        <div className={styles.sub}>
          Interaction {it.index} of {o.name ?? o.definition}
        </div>
      </div>
      <dl className={styles.props}>
        {it.menu_en && (
          <>
            <dt>English</dt>
            <dd lang="en">{it.menu_en}</dd>
          </>
        )}
        <dt>Action</dt>
        <dd>
          <TreeLinkView link={it.action} owner={o.group} />
        </dd>
        <dt>Guard</dt>
        <dd>
          <TreeLinkView link={it.guard} owner={o.group} />
        </dd>
        <dt>Autonomy</dt>
        <dd>{it.autonomy}</dd>
        <dt>Who</dt>
        <dd>{whoText(it.who, it.flags) || "No one"}</dd>
        <dt>Advertises</dt>
        <dd>
          {it.adverts.length
            ? it.adverts.map((a) => <div key={a.motive + a.groups.join()}>{advertLong(a)}</div>)
            : "None"}
        </dd>
        <dt>Flags</dt>
        <dd>{otherFlags(it.flags).join(", ") || "None"}</dd>
      </dl>
    </div>
  );
}
