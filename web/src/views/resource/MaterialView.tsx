// A material (TXMT): its shader family, the textures it samples as thumbnails that open their texture, and its
// properties, colours with a swatch. A texture composed at run time, such as a Sim's face, has no resource to show.
import type { MaterialTexture } from "../../api/MaterialTexture";
import { useImage, useMaterial, useTexture } from "../../lib/queries";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import { useObjectUrl } from "../../ui/objectUrl";
import { slotName, swatch, thumbMip } from "./material";
import styles from "./MaterialView.module.css";
import { Note } from "../../ui/Note";

const THUMB = 128;

function Thumb({ texture }: { texture: MaterialTexture }) {
  const key = texture.key;
  const meta = useTexture(key ?? "", null, !!key);
  const mip = meta.data ? thumbMip(meta.data.mips, THUMB) : 0;
  const image = useImage(key ?? "", null, mip, !!key && !!meta.data);
  const url = useObjectUrl(image.data);
  const label = slotName(texture.property);
  const picture = (
    <span className={styles.picture}>
      {url ? (
        <img src={url} alt={texture.name} />
      ) : (
        <span className={styles.dim}>{key ? "Decoding" : "No resource"}</span>
      )}
    </span>
  );
  return (
    <li className={styles.thumb}>
      {key ? (
        <button type="button" className={styles.open} onClick={() => navigate({ view: "resource", key })} title={key}>
          {picture}
        </button>
      ) : (
        <span title="Composed at run time, or missing">{picture}</span>
      )}
      <span className={styles.slot}>{label}</span>
      <span className={styles.name}>{texture.name}</span>
    </li>
  );
}

export function MaterialView({ resourceKey, copy = null }: { resourceKey: string; copy?: string | null }) {
  const material = useMaterial(resourceKey, copy);
  const m = material.data;
  if (material.error) return <Note kind="error">{material.error.message}</Note>;
  if (!m) return <p className={styles.dim}>Loading</p>;
  return (
    <div className={styles.material}>
      <header>
        <div className={styles.title}>{m.description || m.name}</div>
        <div className={styles.dim}>
          {m.kind}
          {m.description && m.name !== m.description ? `, ${m.name}` : ""}
        </div>
      </header>
      {m.textures.length > 0 && (
        <section className={styles.sect} aria-label="Textures">
          <Label as="h3">Textures</Label>
          <ul className={styles.thumbs}>
            {m.textures.map((t) => (
              <Thumb key={t.property} texture={t} />
            ))}
          </ul>
        </section>
      )}
      <section className={styles.sect} aria-label="Properties">
        <Label as="h3">Properties</Label>
        <table className={styles.table}>
          <tbody>
            {m.properties.map((p) => {
              const colour = /Coef$|Color$|Colour$/i.test(p.name) ? swatch(p.value) : null;
              return (
                <tr key={p.name}>
                  <td className={styles.prop}>{p.name}</td>
                  <td>
                    {colour && <span className={styles.swatch} style={{ background: colour }} />}
                    <span className={styles.value}>{p.value}</span>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </section>
    </div>
  );
}
