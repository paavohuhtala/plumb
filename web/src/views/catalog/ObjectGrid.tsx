// A catalog list of objects as pictures: their thumbnails, names and prices.
import type { ObjectSummary } from "../../api/ObjectSummary";
import { Thumbnail } from "../../ui/Thumbnail";
import { CardGrid } from "./CardGrid";
import { money } from "./objects";
import styles from "./CatalogView.module.css";

function ObjectCard({ item: o }: { item: ObjectSummary }) {
  return (
    <>
      <Thumbnail objectKey={o.key} size={72} />
      <span className={styles.cardName}>{o.name}</span>
      <span className={styles.dim}>{money(o.price)}</span>
    </>
  );
}

export function ObjectGrid({
  id,
  objects,
  at,
  select,
  open,
}: {
  id: string;
  objects: ObjectSummary[];
  /** The selected object's index, or -1. */
  at: number;
  select: (index: number) => void;
  open: (o: ObjectSummary) => void;
}) {
  return (
    <CardGrid
      id={id}
      label="Objects"
      items={objects}
      itemKey={(o) => `${o.key} ${o.uri}`}
      cardTitle={(o) => (o.name_en ? `${o.name}\n${o.name_en}` : o.name)}
      Card={ObjectCard}
      at={at}
      select={select}
      open={open}
    />
  );
}
