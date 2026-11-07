// A catalog record (an XOBJ property set): its properties as a table and, for a floor or wall, the pattern it
// defines: its swatch, with a floor at its scale, and links to its material and texture.
import { PATTERN_PATHS, subsortName, subsortOf } from "../../lib/catalog";
import { useRecord } from "../../lib/queries";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import { LinkButton } from "../../ui/LinkButton";
import { Note } from "../../ui/Note";
import { PatternSwatch } from "../catalog/PatternSwatch";
import { packOf, scaleText } from "../catalog/patterns";
import styles from "./RecordView.module.css";

const open = (key: string) => navigate({ view: "resource", key });

export function RecordView({ resourceKey, copy = null }: { resourceKey: string; copy?: string | null }) {
  const record = useRecord(resourceKey, copy);
  const r = record.data;
  if (record.error) return <Note kind="error">{record.error.message}</Note>;
  if (!r) return <p className={styles.dim}>Loading</p>;
  const p = r.pattern;
  return (
    <div className={styles.record}>
      {p && (
        <section className={styles.pattern} aria-label="Pattern">
          <PatternSwatch pattern={p} size={p.kind === "wall" ? 240 : 168} />
          <div className={styles.facts}>
            <div className={styles.title}>{p.name}</div>
            {p.description && <div className={styles.dim}>{p.description}</div>}
            <dl className={styles.props}>
              <dt>{p.kind === "wall" ? "Wall" : "Floor"}</dt>
              <dd>
                <LinkButton
                  onClick={() => navigate({ view: "catalog", path: `${PATTERN_PATHS[p.kind]}/${subsortOf(p)}` })}
                >
                  {subsortName(subsortOf(p))}
                </LinkButton>
                <span className={styles.dim}>, {packOf(p)}</span>
              </dd>
              {p.kind === "floor" && (
                <>
                  <dt>Repeats every</dt>
                  <dd>
                    {scaleText(p)} {p.scale_u === 1 && p.scale_v === 1 ? "tile" : "tiles"}
                  </dd>
                </>
              )}
              <dt>Material</dt>
              <dd>
                {p.material_key ? (
                  <LinkButton onClick={() => open(p.material_key!)}>{p.material}</LinkButton>
                ) : (
                  <span>{p.material}, not loaded</span>
                )}
              </dd>
              <dt>Texture</dt>
              <dd>
                {p.texture_key ? (
                  <LinkButton onClick={() => open(p.texture_key!)}>{p.texture_name}</LinkButton>
                ) : (
                  <span>{p.texture_name ?? "None"}, not loaded</span>
                )}
              </dd>
            </dl>
          </div>
        </section>
      )}
      <section className={styles.sect} aria-label="Properties">
        <Label as="h2">Properties</Label>
        <table className={styles.table}>
          <tbody>
            {r.properties.map((prop) => (
              <tr key={prop.name}>
                <td className={styles.prop}>{prop.name}</td>
                <td className={styles.value}>{prop.value}</td>
                <td className={styles.kind}>{prop.kind}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </div>
  );
}
