// Entity pages: a tree, or the resource view for any other key. Objects have their own page (views/object).
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "./client";
import { useLang } from "./lib/language";
import { useTree } from "./lib/queries";
import { navigate } from "./route";
import { Overrides, ResourceView } from "./views";
import type { CallTree } from "./api/CallTree";
import type { Library } from "./api/Library";
import type { Named } from "./api/Named";
import type { ResourceText } from "./api/ResourceText";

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
  return entityKind(resourceKey) === "tree" ? (
    <TreeView uri={resourceKey} />
  ) : (
    <ResourceView resourceKey={resourceKey} />
  );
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
  const lang = useLang();
  const calls = useQuery({
    queryKey: [direction, treeKey, depth, lang],
    queryFn: () => get<CallTree>(direction, { key: treeKey, depth, lang }),
    enabled: !!lang,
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
  const tree = useTree(uri);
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
