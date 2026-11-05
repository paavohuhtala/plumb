// Entity pages: an object, a tree, or the resource view for any other key.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "./client";
import { navigate } from "./route";
import { Overrides, ResourceView } from "./views";
import type { CallTree } from "./api/CallTree";
import type { Library } from "./api/Library";
import type { Named } from "./api/Named";
import type { Object as GameObject } from "./api/Object";
import type { ResourceText } from "./api/ResourceText";
import type { Table } from "./api/Table";
import type { Tree } from "./api/Tree";
import type { TreeLink } from "./api/TreeLink";

const hex = (n: number, width = 4) => "0x" + n.toString(16).toUpperCase().padStart(width, "0");

/** Names in parentheses after a count, or nothing. */
const names = (n: string[]) => (n.length ? ` (${n.join(", ")})` : "");

/** What a key or entity URI opens as. */
export function entityKind(key: string): "object" | "tree" | "resource" {
  const rest = key.replace(/^plumb:/, "");
  if (rest.startsWith("object/") || rest.startsWith("OBJD/")) return "object";
  if (rest.startsWith("tree/") || rest.startsWith("BHAV/")) return "tree";
  return "resource";
}

export function EntityView({ resourceKey }: { resourceKey: string }) {
  switch (entityKind(resourceKey)) {
    case "object":
      return <ObjectView uri={resourceKey} />;
    case "tree":
      return <TreeView uri={resourceKey} />;
    case "resource":
      return <ResourceView resourceKey={resourceKey} />;
  }
}

function Failed({ error }: { error: Error | null }) {
  return error ? <p className="error">{error.message}</p> : null;
}

function KeyLink({ named }: { named: Named }) {
  return (
    <button className="link" onClick={() => navigate({ view: "resource", key: named.key })}>
      {named.name ?? named.key}
    </button>
  );
}

function TreeLinkView({ link }: { link: TreeLink | null }) {
  if (!link) return <span className="muted">None</span>;
  if (!link.tree) return <span className="muted">{hex(link.instance)}, not loaded</span>;
  return <KeyLink named={link.tree} />;
}

function LibraryView({ library }: { library: Library }) {
  return (
    <>
      {library.name ?? "Unnamed library"}{" "}
      <span className="muted">
        {library.trees} trees, used by {library.users} groups
      </span>
    </>
  );
}

function Tables({ title, tables, one, many }: { title: string; tables: Table[]; one: string; many: string }) {
  if (!tables.length) return null;
  return (
    <>
      <h2>{title}</h2>
      <table>
        <tbody>
          {tables.map((t) => (
            <tr key={t.key}>
              <td>
                <KeyLink named={{ key: t.key, name: t.name ?? t.key.replace(/^plumb:/, "") }} />
              </td>
              <td className="num">
                {t.count} {t.count === 1 ? one : many}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}

function NamedList({ items }: { items: Named[] }) {
  return (
    <ul>
      {items.map((n) => (
        <li key={n.key}>
          <KeyLink named={n} />
        </li>
      ))}
    </ul>
  );
}

export function ObjectView({ uri }: { uri: string }) {
  const object = useQuery({ queryKey: ["object", uri], queryFn: () => get<GameObject>("object", { key: uri }) });
  const o = object.data;
  return (
    <section>
      <Failed error={object.error} />
      {o && (
        <>
          <h1>{o.name ?? o.definition}</h1>
          <p className="muted">{o.definition}</p>
          {o.description && <p>{o.description}</p>}
          <dl>
            <dt>Price</dt>
            <dd>§{o.price}</dd>
            <dt>GUID</dt>
            <dd className="mono">{hex(o.guid, 8)}</dd>
            <dt>Group</dt>
            <dd className="mono">{o.group}</dd>
            <dt>Library</dt>
            <dd>{o.library ? <LibraryView library={o.library} /> : <span className="muted">None</span>}</dd>
            <dt>Pack</dt>
            <dd>{o.layer === "game" ? o.pack : "User content"}</dd>
          </dl>
          {o.interactions.length > 0 && (
            <>
              <h2>Interactions</h2>
              <table>
                <thead>
                  <tr>
                    <th className="num">#</th>
                    <th>Menu</th>
                    <th>Action</th>
                    <th>Guard</th>
                    <th className="num">Autonomy</th>
                  </tr>
                </thead>
                <tbody>
                  {o.interactions.map((it) => (
                    <tr key={it.index}>
                      <td className="num">{it.index}</td>
                      <td>{it.menu ?? <span className="muted">No menu text</span>}</td>
                      <td>
                        <TreeLinkView link={it.action} />
                      </td>
                      <td>
                        <TreeLinkView link={it.guard} />
                      </td>
                      <td className="num">{it.autonomy}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
          {o.events.length > 0 && (
            <>
              <h2>Events</h2>
              <table>
                <tbody>
                  {o.events.map((e) => (
                    <tr key={e.index}>
                      <td>{e.event}</td>
                      <td>
                        <TreeLinkView link={e.action} />
                      </td>
                      <td>{e.guard && <TreeLinkView link={e.guard} />}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
          {o.trees.length > 0 && (
            <>
              <h2>Trees</h2>
              <NamedList items={o.trees} />
            </>
          )}
          <Tables title="Constants" tables={o.constants} one="value" many="values" />
          <Tables title="Strings" tables={o.strings} one="string" many="strings" />
          {o.tiles.length > 0 && (
            <>
              <h2>Tiles</h2>
              <NamedList items={o.tiles} />
            </>
          )}
          {o.others.length > 0 && (
            <>
              <h2>Other objects in the group</h2>
              <NamedList items={o.others} />
            </>
          )}
          <h2>Definition overrides</h2>
          <Overrides resourceKey={o.key} fields />
        </>
      )}
    </section>
  );
}

function Code({ treeKey }: { treeKey: string }) {
  const text = useQuery({ queryKey: ["read", treeKey], queryFn: () => get<ResourceText>("read", { key: treeKey }) });
  return (
    <>
      <Failed error={text.error} />
      {text.data && <pre className="code">{text.data.text ?? text.data.note ?? "Raw"}</pre>}
    </>
  );
}

function Calls({ treeKey }: { treeKey: string }) {
  const [direction, setDirection] = useState<"callers" | "callees">("callers");
  const [depth, setDepth] = useState(2);
  const calls = useQuery({
    queryKey: [direction, treeKey, depth],
    queryFn: () => get<CallTree>(direction, { key: treeKey, depth }),
  });
  return (
    <>
      <p>
        <button disabled={direction === "callers"} onClick={() => setDirection("callers")}>
          Callers
        </button>{" "}
        <button disabled={direction === "callees"} onClick={() => setDirection("callees")}>
          Callees
        </button>{" "}
        <label>
          Depth{" "}
          <select value={depth} onChange={(e) => setDepth(Number(e.target.value))}>
            {[1, 2, 3, 4, 5].map((d) => (
              <option key={d}>{d}</option>
            ))}
          </select>
        </label>
      </p>
      <Failed error={calls.error} />
      {calls.data && calls.data.nodes.length === 0 && <p className="muted">None</p>}
      <ul className="calls">
        {calls.data?.nodes.map((n, i) => (
          // A flattened tree, where the same callee can repeat: its position is its identity.
          // oxlint-disable-next-line react/no-array-index-key
          <li key={i} style={{ paddingLeft: `${(n.depth - 1) * 1.25}rem` }}>
            {n.key ? <KeyLink named={{ key: n.key, name: n.name }} /> : <span className="muted">{n.label}</span>}
            {n.via !== "call" && (
              <span className="muted">
                {" "}
                {n.label && n.via.startsWith("hook")
                  ? `${n.label} ${n.via}`
                  : `${n.label ? `"${n.label}" ` : ""}${n.via}`}
              </span>
            )}
            {n.repeat && <span className="muted"> (above)</span>}
            {n.more > 0 && <span className="muted"> and {n.more} more</span>}
          </li>
        ))}
      </ul>
      {calls.data && calls.data.more > 0 && <p className="muted">And {calls.data.more} more</p>}
      {calls.data?.truncated && <p className="muted">Cut short at the node limit</p>}
    </>
  );
}

export function TreeView({ uri }: { uri: string }) {
  const tree = useQuery({ queryKey: ["tree", uri], queryFn: () => get<Tree>("tree", { key: uri }) });
  const t = tree.data;
  return (
    <section>
      <Failed error={tree.error} />
      {t && (
        <>
          <h1>{t.name ?? t.key}</h1>
          <p className="muted mono">{t.key}</p>
          <dl>
            <dt>Scope</dt>
            <dd>{t.scope}</dd>
            {t.objects.length > 0 && (
              <>
                <dt>Objects</dt>
                <dd>
                  {t.objects.map((o, i) => (
                    <span key={o.key}>
                      {i > 0 && ", "}
                      <KeyLink named={o} />
                    </span>
                  ))}
                </dd>
              </>
            )}
            {t.library && (
              <>
                <dt>Library</dt>
                <dd>
                  <LibraryView library={t.library} />
                </dd>
              </>
            )}
            <dt>Nodes</dt>
            <dd>{t.nodes}</dd>
            <dt>Params</dt>
            <dd>
              {t.args}
              {names(t.param_names)}
            </dd>
            <dt>Locals</dt>
            <dd>
              {t.locals}
              {names(t.local_names)}
            </dd>
            <dt>Pack</dt>
            <dd>
              {t.layer === "game" ? t.pack : "User content"}
              {t.copies > 1 && <span className="muted"> {t.copies} live copies</span>}
            </dd>
          </dl>
          <h2>Code</h2>
          <Code treeKey={t.key} />
          <h2>Calls</h2>
          <Calls treeKey={t.key} />
          {t.runs.length > 0 && (
            <>
              <h2>Run by</h2>
              <ul>
                {t.runs.map((r) => (
                  <li key={r.key + r.via + r.site}>
                    <KeyLink named={{ key: r.key, name: r.key.replace(/^plumb:/, "") }} />{" "}
                    <span className="muted">
                      {r.via.startsWith("hook")
                        ? `${r.label ?? ""} ${r.via}`
                        : `interaction ${r.site} "${r.label ?? ""}" ${r.via}`}
                    </span>
                  </li>
                ))}
              </ul>
            </>
          )}
          <h2>Overrides</h2>
          <Overrides resourceKey={t.key} fields={false} />
        </>
      )}
    </section>
  );
}
