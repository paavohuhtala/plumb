// What the editor area shows for each route.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "./client";
import { navigate } from "./route";
import type { Changes } from "./api/Changes";
import type { Entry } from "./api/Entry";
import type { History } from "./api/History";
import type { OverrideStack } from "./api/OverrideStack";
import type { Pack } from "./api/Pack";
import type { Page } from "./api/Page";
import type { Status } from "./api/Status";

const hex = (n: number, width = 8) => n.toString(16).toUpperCase().padStart(width, "0");

function Failed({ error }: { error: Error | null }) {
  return error ? <p className="error">{error.message}</p> : null;
}

export function Home() {
  const status = useQuery({ queryKey: ["status"], queryFn: () => get<Status>("status") });
  const packs = useQuery({ queryKey: ["packs"], queryFn: () => get<Pack[]>("packs") });
  const s = status.data;
  return (
    <section>
      <h1>Your game</h1>
      <Failed error={status.error ?? packs.error} />
      {s && (
        <dl>
          <dt>Game</dt>
          <dd>{s.game_dir}</dd>
          <dt>User folder</dt>
          <dd>{s.user_dir ?? "none"}</dd>
          <dt>Game index</dt>
          <dd>
            {s.game_index.packages} packages, {s.game_index.entries} resources
          </dd>
          <dt>User content</dt>
          <dd>
            {s.user_index ? `${s.user_index.packages} packages, ${s.user_index.entries} resources` : "not indexed"}
          </dd>
        </dl>
      )}
      <table>
        <thead>
          <tr>
            <th>Pack</th>
            <th className="num">Loaded</th>
            <th className="num">History</th>
            <th className="num">Locale</th>
            <th className="num">Save data</th>
          </tr>
        </thead>
        <tbody>
          {packs.data?.map((p) => (
            <tr key={p.layer + p.code}>
              <td>{p.layer === "user" ? "User content" : p.code}</td>
              <td className="num">{p.live}</td>
              <td className="num">{p.history}</td>
              <td className="num">{p.locale}</td>
              <td className="num">{p.template}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

const PAGE = 500;

export function PackageView({ path, onSelect }: { path: string; onSelect: (e: Entry) => void }) {
  const [offset, setOffset] = useState(0);
  const [selected, setSelected] = useState<number>();
  const entries = useQuery({
    queryKey: ["entries", path, offset],
    queryFn: () => get<Page<Entry>>("entries", { package: path, offset, limit: PAGE }),
  });
  const page = entries.data;
  return (
    <section>
      <h1>{path.split("/").pop()}</h1>
      <p className="muted">{path}</p>
      <Failed error={entries.error} />
      {page && (
        <p>
          {page.total} resources
          {page.total > PAGE && (
            <>
              {", "}
              {offset + 1}–{Math.min(offset + PAGE, page.total)}{" "}
              <button disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE))}>
                Previous
              </button>{" "}
              <button disabled={offset + PAGE >= page.total} onClick={() => setOffset(offset + PAGE)}>
                Next
              </button>
            </>
          )}
        </p>
      )}
      <table>
        <thead>
          <tr>
            <th>Type</th>
            <th>Group</th>
            <th>Instance</th>
            <th>Resource</th>
            <th className="num">Size</th>
          </tr>
        </thead>
        <tbody>
          {page?.items.map((e) => (
            <tr
              key={e.idx}
              className={e.idx === selected ? "on" : undefined}
              onClick={() => {
                setSelected(e.idx);
                onSelect(e);
              }}
              onDoubleClick={() => navigate({ view: "resource", key: e.key })}
            >
              <td>{e.type_name}</td>
              <td className="mono">{hex(e.group)}</td>
              <td className="mono">{hex(e.instance)}</td>
              <td className="mono">{e.resource ? hex(e.resource) : ""}</td>
              <td className="num">{e.size ?? "unreadable"}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

function ChangeList({ changes }: { changes: Changes | null }) {
  if (!changes) return null;
  if (changes.kind === "none") return <p className="muted">No fields to compare</p>;
  return (
    <ul className="changes">
      {changes.fields.map((c) => (
        <li key={c.path}>
          <code>{c.path}</code> {c.old ?? "–"} → {c.new ?? "–"}
        </li>
      ))}
      {changes.more > 0 && <li className="muted">and {changes.more} more fields</li>}
    </ul>
  );
}

export function Overrides({ resourceKey, fields }: { resourceKey: string; fields: boolean }) {
  const stack = useQuery({
    queryKey: ["overrides", resourceKey, fields],
    queryFn: () => get<OverrideStack>("overrides", { key: resourceKey, fields }),
  });
  return (
    <>
      <Failed error={stack.error} />
      {stack.data && stack.data.copies.length === 0 && <p className="muted">No loaded copy</p>}
      <ol className="stack">
        {stack.data?.copies.map((c, i) => (
          <li key={c.package + c.resource}>
            {i === 0 && <strong>Wins </strong>}
            <button className="link" onClick={() => navigate({ view: "package", path: c.package })}>
              {c.layer === "game" ? `${c.pack} ${c.rel}` : c.rel}
            </button>
            {c.resource !== 0 && <span className="mono"> {hex(c.resource)}</span>}
            {c.same_as_beneath && <span className="muted"> same as the copy beneath</span>}
            <ChangeList changes={c.changes} />
          </li>
        ))}
      </ol>
    </>
  );
}

function PackHistory({ resourceKey }: { resourceKey: string }) {
  const history = useQuery({
    queryKey: ["history", resourceKey],
    queryFn: () => get<History>("history", { key: resourceKey, fields: true }),
  });
  if (history.error) return <Failed error={history.error} />;
  if (!history.data?.files.length) return null;
  return (
    <>
      <h2>History</h2>
      {history.data.files.map((f) => (
        <div key={f.rel + f.resource}>
          <p>{f.rel}</p>
          <ol className="stack">
            {f.versions.map((v) => (
              <li key={v.packs[0]}>
                {v.packs.length > 1 ? `${v.packs[0]}–${v.packs[v.packs.length - 1]}` : v.packs[0]}
                {!v.hash && <span className="muted"> absent</span>}
                <ChangeList changes={v.changes} />
              </li>
            ))}
          </ol>
        </div>
      ))}
    </>
  );
}

export function ResourceView({ resourceKey }: { resourceKey: string }) {
  return (
    <section>
      <h1 className="mono">{resourceKey}</h1>
      <h2>Overrides</h2>
      <Overrides resourceKey={resourceKey} fields />
      <PackHistory resourceKey={resourceKey} />
    </section>
  );
}

export function Inspector({ entry }: { entry?: Entry }) {
  if (!entry) return <aside className="inspector muted">Select a resource</aside>;
  return (
    <aside className="inspector">
      <h2>{entry.type_name}</h2>
      <dl>
        <dt>Key</dt>
        <dd>
          <button className="link mono" onClick={() => navigate({ view: "resource", key: entry.key })}>
            {entry.key}
          </button>
        </dd>
        <dt>Size</dt>
        <dd>
          {entry.size ?? "unreadable"} ({entry.stored} stored)
        </dd>
        <dt>Hash</dt>
        <dd className="mono">{entry.hash ?? "none"}</dd>
      </dl>
      <h3>Overrides</h3>
      <Overrides resourceKey={entry.key} fields={false} />
    </aside>
  );
}
