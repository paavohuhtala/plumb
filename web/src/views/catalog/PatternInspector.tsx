// The inspector for a floor or wall picked in a catalog list: its swatch, what the catalog says of it, and links to the
// resources behind it: the definition, the material and the texture.
import type { PatternSummary } from "../../api/PatternSummary";
import type { Provenance } from "../../api/Provenance";
import { num } from "../../lib/format";
import { useTexture } from "../../lib/queries";
import { navigate } from "../../route";
import { LinkButton } from "../../ui/LinkButton";
import styles from "../../ui/Inspector.module.css";
import { PatternSwatch } from "./PatternSwatch";
import { subsortName, subsortOf } from "../../lib/catalog";
import { guidText, packOf, scaleText } from "./patterns";
import { money } from "./objects";

const PROVENANCE: Record<Provenance, string> = {
  maxis: "Maxis",
  maxis_replaced: "Replaces a Maxis file",
  added: "Added to the game folder",
  unknown: "Probably not Maxis's",
};

const open = (key: string) => navigate({ view: "resource", key });

export function PatternInspector({ pattern: p }: { pattern: PatternSummary }) {
  const texture = useTexture(p.texture_key ?? "", null, !!p.texture_key);
  return (
    <div className={styles.inspector}>
      <PatternSwatch pattern={p} size={p.kind === "wall" ? 240 : 168} />
      <div>
        <h3>{p.name}</h3>
        {p.description && <div className={styles.sub}>{p.description}</div>}
        {!p.listed && <div className={styles.sub}>{p.deprecated ? "Deprecated" : "Not in the catalog"}</div>}
      </div>
      <dl className={styles.props}>
        <dt>Subsort</dt>
        <dd>{subsortName(subsortOf(p))}</dd>
        {p.surface && (
          <>
            <dt>Surface</dt>
            <dd>{p.surface}</dd>
          </>
        )}
        {p.price !== null && (
          <>
            <dt>Price</dt>
            <dd>{money(p.price)}</dd>
          </>
        )}
        {p.guid !== null && (
          <>
            <dt>GUID</dt>
            <dd className={styles.code}>{guidText(p)}</dd>
          </>
        )}
        {p.pattern && (
          <>
            <dt>Pattern</dt>
            <dd className={styles.code}>{p.pattern}</dd>
          </>
        )}
        <dt>Texture</dt>
        <dd>
          {p.texture_key ? (
            <LinkButton onClick={() => open(p.texture_key!)}>{p.texture_name}</LinkButton>
          ) : (
            <span>{p.texture_name ?? "None"}, not loaded</span>
          )}
          {texture.data && (
            <div className={styles.sub}>
              {num(texture.data.width)} × {num(texture.data.height)}
            </div>
          )}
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
        {p.resource && (
          <>
            <dt>Definition</dt>
            <dd>
              <LinkButton onClick={() => open(p.resource!)}>{p.resource.split("/").slice(-2).join("/")}</LinkButton>
            </dd>
          </>
        )}
        <dt>Pack</dt>
        <dd>{packOf(p)}</dd>
        <dt>File</dt>
        <dd className={styles.code}>{p.rel}</dd>
        {(p.mod_name || p.provenance) && (
          <>
            <dt>Source</dt>
            <dd>{p.mod_name ?? PROVENANCE[p.provenance!]}</dd>
          </>
        )}
      </dl>
    </div>
  );
}
