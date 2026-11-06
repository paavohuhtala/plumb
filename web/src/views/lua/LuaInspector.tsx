// The inspector for a Lua function: how it is called, what it does to the game, where it works and how it fails.
import type { LuaFunction } from "../../api/LuaFunction";
import type { LuaOwner } from "../../api/LuaOwner";
import { useLua } from "../../lib/queries";
import { callName, effectName, ownerKind, ownerTitle, paramList, resultList } from "./lua";
import styles from "../../ui/Inspector.module.css";

export function LuaInspector({ owner, fn }: { owner: LuaOwner; fn: LuaFunction }) {
  const api = useLua().data;
  const effect = api?.effects.find((e) => e.name === fn.effect);
  const results = resultList(fn);
  return (
    <div className={styles.inspector}>
      <div>
        <h3>{callName(owner, fn)}</h3>
        <div className={styles.sub}>
          {fn.call === "method" ? "Method" : "Function"}
          {owner.name ? `, ${ownerKind(owner).toLowerCase()} ${ownerTitle(owner)}` : ""}
        </div>
      </div>
      <dl className={styles.props}>
        <dt>Params</dt>
        <dd className={styles.code}>{paramList(fn)}</dd>
        <dt>Returns</dt>
        <dd className={results ? styles.code : undefined}>{results || "Nothing"}</dd>
        <dt>Effect</dt>
        <dd>
          {effectName(fn.effect)}
          {effect && `: ${effect.description}`}
        </dd>
        <dt>States</dt>
        <dd>{fn.states.join(" and ")}</dd>
        {fn.errors.length > 0 && (
          <>
            <dt>Errors</dt>
            <dd className={styles.text}>{fn.errors.join("\n")}</dd>
          </>
        )}
        <dt>Handler</dt>
        <dd className={styles.code}>{fn.address}</dd>
      </dl>
    </div>
  );
}
