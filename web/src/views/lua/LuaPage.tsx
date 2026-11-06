// The game's Lua API: the global functions, then each namespace table and class with its functions and constants,
// as the executable registers them. A function shows in the inspector when picked; the filter narrows the list.
import type { LuaOwnerKind } from "../../api/LuaOwnerKind";
import { useEffect, useRef, useState } from "react";
import type { LuaApi } from "../../api/LuaApi";
import type { LuaOwner } from "../../api/LuaOwner";
import { useEditors } from "../../lib/editors";
import { useLua } from "../../lib/queries";
import { href, navigate, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { SearchField } from "../../ui/SearchField";
import { effectName, filterOwners, ownerAnchor, ownerKind, ownerTitle, signature } from "./lua";
import styles from "./LuaPage.module.css";
import { Note, QueryState } from "../../ui/Note";

const ORDER: Record<LuaOwnerKind, number> = { global: 0, namespace: 1, class: 2 };

/** Owners in reading order: the globals, the namespaces, then the classes, each by name. */
const ordered = (api: LuaApi) =>
  api.owners.toSorted((a, b) => ORDER[a.kind] - ORDER[b.kind] || a.name.localeCompare(b.name));

function Owner({ owner, tabId, route }: { owner: LuaOwner; tabId: string; route: Route }) {
  const at = href(route);
  const pick = useEditors((s) => s.pick);
  const picked = useEditors((s) => {
    const p = s.picked;
    return p?.tabId === tabId && p.at === at && p.item.kind === "lua" ? p.item.fn.id : undefined;
  });
  const count = owner.functions.length + (owner.kind === "class" ? 1 : 0);
  return (
    <section className={styles.owner} aria-label={ownerTitle(owner)} data-anchor={ownerAnchor(owner)}>
      <header className={styles.head}>
        <h2>{ownerTitle(owner)}</h2>
        <span>
          {ownerKind(owner)}, {count} {count === 1 ? "function" : "functions"}
        </span>
      </header>
      {owner.constants.length > 0 && (
        <dl className={styles.constants}>
          {owner.constants.map((c) => (
            <div key={c.name}>
              <dt>{owner.name ? `${owner.name}.${c.name}` : c.name}</dt>
              <dd>{c.value}</dd>
            </div>
          ))}
        </dl>
      )}
      <ul className={styles.functions}>
        {owner.kind === "class" && (
          <li>
            <span className={styles.row} data-plain>
              <code>{owner.name}.new()</code>
              <span className={styles.effect}>creates one</span>
            </span>
          </li>
        )}
        {owner.functions.map((f) => (
          <li key={f.id} data-anchor={f.id}>
            <button
              type="button"
              className={styles.row}
              aria-pressed={picked === f.id}
              onClick={() => pick(tabId, route, { kind: "lua", owner, fn: f })}
            >
              <code>{signature(owner, f)}</code>
              <span className={styles.effect}>{effectName(f.effect)}</span>
              {f.states.length === 1 && <span className={styles.state}>{f.states[0]} only</span>}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function LuaPage({ tabId, at }: { tabId: string; at?: string }) {
  const lua = useLua();
  const [filter, setFilter] = useState("");
  const body = useRef<HTMLDivElement>(null);
  const route: Route = at ? { view: "lua", at } : { view: "lua" };
  const api = lua.data;
  const owners = api ? filterOwners(ordered(api), filter) : [];

  // Opening the page at an owner or a function scrolls to it, and picks the function.
  useEffect(() => {
    if (!api || !at) return;
    body.current?.querySelector(`[data-anchor="${CSS.escape(at)}"]`)?.scrollIntoView({ block: "start" });
    const owner = api.owners.find((o) => o.functions.some((f) => f.id === at));
    const fn = owner?.functions.find((f) => f.id === at);
    if (owner && fn) useEditors.getState().pick(tabId, { view: "lua", at }, { kind: "lua", owner, fn });
  }, [api, at, tabId]);

  return (
    <div className={styles.view}>
      <LocationBar crumbs={[{ name: "Documentation", onClick: () => navigate({ view: "docs" }) }, { name: "Lua API" }]}>
        <SearchField className={styles.filter} label="Filter functions" value={filter} onChange={setFilter} />
      </LocationBar>
      <div className={styles.scroller} ref={body}>
        <QueryState query={lua} className={styles.note} />
        {api && (
          <div className={styles.page}>
            <dl className={styles.intro}>
              <div>
                <dt>Lua</dt>
                <dd>{api.lua}</dd>
              </div>
              {api.states.map((s) => (
                <div key={s.name}>
                  <dt>{s.name}</dt>
                  <dd>{s.description}</dd>
                </div>
              ))}
            </dl>
            {owners.length === 0 && <Note className={styles.note}>No functions match.</Note>}
            {owners.map((o) => (
              <Owner key={ownerAnchor(o)} owner={o} tabId={tabId} route={route} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
