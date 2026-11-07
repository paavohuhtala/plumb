// The inspector for an object picked in a catalog list: its picture, what the list shows, and the way to open it.
import { Fragment } from "react";
import type { ObjectSummary } from "../../api/ObjectSummary";
import { categoryName } from "../../lib/catalog";
import { useCatalog } from "../../lib/queries";
import { navigate } from "../../route";
import { Button } from "../../ui/Button";
import { guidOf, money, needName, packOf } from "./objects";
import styles from "../../ui/Inspector.module.css";
import { Thumbnail } from "../../ui/Thumbnail";

export function ObjectInspector({ object: o }: { object: ObjectSummary }) {
  const catalog = useCatalog();
  return (
    <div className={styles.inspector}>
      <Thumbnail
        objectKey={o.key}
        size={128}
        onOpen={() => navigate({ view: "viewer", key: o.key }, { newTab: true })}
      />
      <div>
        <h3>{o.name}</h3>
        {o.name_en && (
          <div className={styles.sub} lang="en">
            {o.name_en}
          </div>
        )}
        {o.definition && o.definition !== o.name && <div className={styles.sub}>{o.definition}</div>}
      </div>
      <dl className={styles.props}>
        <dt>Price</dt>
        <dd>{money(o.price)}</dd>
        {o.ratings.map((r) => (
          <Fragment key={r.need}>
            <dt>{needName(r.need)}</dt>
            <dd>{r.value}</dd>
          </Fragment>
        ))}
        <dt>Category</dt>
        <dd>{categoryName(catalog.data, o.category)}</dd>
        <dt>GUID</dt>
        <dd className={styles.code}>{guidOf(o)}</dd>
        {o.library && (
          <>
            <dt>Library</dt>
            <dd>{o.library}</dd>
          </>
        )}
        <dt>Pack</dt>
        <dd>{packOf(o)}</dd>
      </dl>
      <div>
        <Button variant="primary" onClick={() => navigate({ view: "resource", key: o.uri })}>
          Open
        </Button>
      </div>
    </div>
  );
}
