// An object's colour options: each swatch its MMATs offer, the default first, with the material each subset of the
// model wears in it. A material opens its MMAT.
import { useColours } from "../../lib/queries";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import styles from "./Colours.module.css";

export function Colours({ objectKey }: { objectKey: string }) {
  const colours = useColours(objectKey);
  const swatches = colours.data?.swatches ?? [];
  if (colours.error || swatches.length < 2) return null;
  return (
    <section className={styles.colours} aria-label="Colours">
      <Label as="h3">Colours</Label>
      <ul className={styles.swatches}>
        {swatches.map((s, i) => (
          <li key={s.family} className={styles.swatch} data-default={s.default || undefined}>
            <div className={styles.name}>{s.default ? "Default" : `Option ${i + (swatches[0].default ? 0 : 1)}`}</div>
            <ul className={styles.materials}>
              {s.materials.map((m) => (
                <li key={m.key}>
                  <span className={styles.subset}>{m.subset}</span>
                  <button
                    type="button"
                    className={styles.link}
                    onClick={() => navigate({ view: "resource", key: m.key })}
                  >
                    {m.material}
                  </button>
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
    </section>
  );
}
