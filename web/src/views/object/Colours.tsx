// An object's colour options: for each subset of the model that has a choice, the swatches its MMATs offer, the
// default first, each with its material's base texture. A swatch's material opens its MMAT.
import type { Size } from "../../api/Size";
import type { Swatch } from "../../api/Swatch";
import { useColours, useImage, useMaterial, useTexture } from "../../lib/queries";
import { navigate } from "../../route";
import { Label } from "../../ui/Label";
import { useObjectUrl } from "../../ui/objectUrl";
import styles from "./Colours.module.css";
import { LinkButton } from "../../ui/LinkButton";

/** The smallest mip level still `size` pixels on its longer side, or the largest if none is. */
export function mipFor(mips: Size[], size: number): number {
  let i = 0;
  while (i + 1 < mips.length && Math.max(mips[i + 1].width, mips[i + 1].height) >= size) i++;
  return i;
}

/** Swatches by the subsets they colour, in first-seen order, the default first in each. Each subset picks its
 *  colour on its own, so these are the choices. */
export function bySubset(swatches: Swatch[]): [string, Swatch[]][] {
  const groups = new Map<string, Swatch[]>();
  for (const s of swatches) {
    const subsets = s.materials.map((m) => m.subset).join(", ");
    groups.set(subsets, [...(groups.get(subsets) ?? []), s]);
  }
  return [...groups].map(([subsets, list]) => [subsets, list.toSorted((a, b) => +b.default - +a.default)]);
}

/** Material names without the `_txmt` suffix and the words before an underscore that they all share, so
 *  `tvcenterexpedit_frame_white_txmt` and `tvcenterexpedit_frame_blackbrown_txmt` read `white` and `blackbrown`. */
export function shortNames(names: string[]): string[] {
  const bare = names.map((n) => n.replace(/_txmt$/i, ""));
  if (bare.length < 2) return bare;
  let cut = 0;
  for (let i = 0; i < bare[0].length; i++) {
    if (bare.some((n) => n[i] !== bare[0][i])) break;
    if (bare[0][i] === "_") cut = i + 1;
  }
  return bare.map((n) => n.slice(cut));
}

/** A material's base texture, drawn small. */
function BaseTexture({ materialKey }: { materialKey: string }) {
  const material = useMaterial(materialKey);
  const base = material.data?.textures.find((t) => t.property === "stdMatBaseTextureName");
  const key = base?.key ?? "";
  const texture = useTexture(key, null, !!key);
  const mip = mipFor(texture.data?.mips ?? [], 80);
  const image = useImage(key, null, mip, !!texture.data);
  const url = useObjectUrl(image.data);
  return url ? <img className={styles.texture} src={url} alt={base?.name} /> : <span className={styles.texture} />;
}

export function Colours({ objectKey }: { objectKey: string }) {
  const colours = useColours(objectKey);
  const groups = bySubset(colours.data?.swatches ?? []).filter(([, list]) => list.length > 1);
  if (colours.error || groups.length === 0) return null;
  return (
    <section className={styles.colours} aria-label="Colours">
      <Label as="h3">Colours</Label>
      {groups.map(([subsets, list]) => {
        const materials = list.flatMap((s) => s.materials);
        const names = shortNames(materials.map((m) => m.material));
        const short = new Map(materials.map((m, i) => [m.key, names[i]]));
        return (
          <section key={subsets} className={styles.group} aria-label={subsets || "Model"}>
            <div className={styles.subset}>{subsets || "Model"}</div>
            <ul className={styles.swatches}>
              {list.map((s) => {
                const first = s.materials[0];
                return (
                  <li key={s.family} className={styles.swatch}>
                    {first?.material_key ? (
                      <BaseTexture materialKey={first.material_key} />
                    ) : (
                      <span className={styles.texture} />
                    )}
                    {s.materials.map((m) => (
                      <LinkButton
                        key={m.key}
                        className={styles.link}
                        title={m.material}
                        onClick={() => navigate({ view: "resource", key: m.key })}
                      >
                        {short.get(m.key)}
                      </LinkButton>
                    ))}
                    {s.default && <span className={styles.default}>Default</span>}
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </section>
  );
}
