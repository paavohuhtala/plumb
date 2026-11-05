// The shell: title bar with go to, browser, editor, inspector, output and status bar.
import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { get, token, useEvents } from "./client";
import { navigate, useRoute, type Route } from "./route";
import { Browser } from "./Browser";
import { EntityView } from "./EntityView";
import { Home, Inspector, PackageView } from "./views";
import type { Entry } from "./api/Entry";
import type { Event } from "./api/Event";
import type { Status } from "./api/Status";

type Logged = { id: number; at: Date; event: Event };

let logged = 0;

const layer = (l: string) => (l === "game" ? "Game" : "User content");

function describe(e: Event): string {
  switch (e.type) {
    case "hello":
      return `Connected to plumb ${e.version}`;
    case "indexing":
      return `${layer(e.layer)}: indexing`;
    case "indexed":
      return `${layer(e.layer)}: indexed, ${e.read} packages read, ${e.removed} removed`;
    case "index_failed":
      return `${layer(e.layer)}: indexing failed: ${e.message}`;
  }
}

/** Opens a key URI typed or pasted into the title bar. */
function GoTo() {
  const [text, setText] = useState("");
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") {
        e.preventDefault();
        input.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        const key = text.trim();
        if (key) navigate({ view: "resource", key: key.startsWith("plumb:") ? key : `plumb:${key}` });
      }}
    >
      <input
        ref={input}
        className="goto"
        placeholder="Go to key, e.g. OBJD/7F03B3AF/41A7 (Ctrl P)"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
    </form>
  );
}

export function App() {
  const route = useRoute();
  const client = useQueryClient();
  const [log, setLog] = useState<Logged[]>([]);
  // The entry picked in a package list, kept only while its route is shown.
  const [picked, setPicked] = useState<{ route: Route; entry: Entry }>();
  const entry = picked?.route === route ? picked.entry : undefined;
  const onEvent = useCallback(
    (event: Event) => {
      setLog((l) => [...l.slice(-199), { id: logged++, at: new Date(), event }]);
      if (event.type === "indexed") void client.invalidateQueries();
      if (event.type === "indexing") void client.invalidateQueries({ queryKey: ["status"] });
    },
    [client],
  );
  const connected = useEvents(onEvent);
  const status = useQuery({ queryKey: ["status"], queryFn: () => get<Status>("status") });

  if (!token) return <p className="error">Open this page with plumb ide.</p>;
  return (
    <div className="shell">
      <header>
        <button className="link" onClick={() => navigate({ view: "home" })}>
          Your game
        </button>
        <GoTo />
      </header>
      <Browser selected={route.view === "package" ? route.path : undefined} />
      <main>
        {route.view === "home" && <Home />}
        {route.view === "package" && (
          <PackageView key={route.path} path={route.path} onSelect={(e) => setPicked({ route, entry: e })} />
        )}
        {route.view === "resource" && <EntityView key={route.key} resourceKey={route.key} />}
      </main>
      <Inspector entry={entry} />
      <section className="output">
        {log.map((l) => (
          <div key={l.id}>
            <span className="muted">{l.at.toLocaleTimeString()}</span> {describe(l.event)}
          </div>
        ))}
      </section>
      <footer>
        <span>{connected ? "Connected" : "Not connected"}</span>
        <span>{status.data?.indexing ? "Indexing" : "Index up to date"}</span>
      </footer>
    </div>
  );
}
