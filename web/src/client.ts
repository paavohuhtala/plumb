// Talking to the daemon: the session token, JSON requests and the event websocket.
import { useEffect, useState } from "react";
import type { DaemonEvent } from "./lib/events";
import { reconnectDelay, useSession } from "./lib/session";

const TOKEN_KEY = "plumb-token";

/** The session token: from `#token=` when the page is opened by `plumb ide`, then kept for the tab. */
function readToken(): string | null {
  const fromHash = new URLSearchParams(location.hash.slice(1)).get("token");
  if (fromHash) {
    try {
      sessionStorage.setItem(TOKEN_KEY, fromHash);
    } catch {
      // Storage can be unavailable; the token then lasts until reload.
    }
    history.replaceState(null, "", location.pathname + location.search);
    return fromHash;
  }
  try {
    return sessionStorage.getItem(TOKEN_KEY);
  } catch {
    return null;
  }
}

export const token = readToken();

export class ApiFailure extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

/** What a 401 means to the person: the daemon is running, with another token than this page has. */
export const SESSION_ENDED = "The daemon no longer accepts this page. Open it again with plumb ide.";

type Params = Record<string, string | number | boolean | undefined>;

/** A request to the daemon, failing with an ApiFailure that carries the daemon's message when it isn't answered. */
async function request(
  path: string,
  params: Params,
  init: { method?: string; headers?: Record<string, string>; body?: string } = {},
): Promise<Response> {
  const query = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v !== undefined) query.set(k, String(v));
  const response = await fetch(query.size ? `/api/${path}?${query}` : `/api/${path}`, {
    ...init,
    headers: { Authorization: `Bearer ${token}`, ...init.headers },
  });
  if (response.status === 401) {
    useSession.getState().lose();
    throw new ApiFailure(SESSION_ENDED, 401);
  }
  if (!response.ok) {
    const body = (await response.json().catch(() => null)) as { message?: string } | null;
    throw new ApiFailure(body?.message ?? response.statusText, response.status);
  }
  return response;
}

export async function get<T>(path: string, params: Params = {}): Promise<T> {
  return (await (await request(path, params)).json()) as T;
}

/** A binary answer, such as a resource's decompressed bytes. */
export async function getBytes(path: string, params: Params = {}): Promise<ArrayBuffer> {
  return (await request(path, params)).arrayBuffer();
}

/** A binary answer from a URL the daemon gave (an `/api/…` path with its query), with its content type. */
export async function getBinaryAt(url: string): Promise<{ bytes: ArrayBuffer; type: string }> {
  const u = new URL(url, location.origin);
  // Anything else the model names, such as a fixture file, is a plain file.
  if (!u.pathname.startsWith("/api/")) {
    const response = await fetch(u);
    if (!response.ok) throw new ApiFailure(response.statusText, response.status);
    return { bytes: await response.arrayBuffer(), type: response.headers.get("Content-Type") ?? "" };
  }
  const response = await request(u.pathname.replace(/^\/api\//, ""), Object.fromEntries(u.searchParams));
  return { bytes: await response.arrayBuffer(), type: response.headers.get("Content-Type") ?? "" };
}

/** Sends `body` as JSON to an operation of the daemon's. */
export async function post<T>(path: string, body: unknown): Promise<T> {
  const response = await request(
    path,
    {},
    { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) },
  );
  return response.status === 204 ? (undefined as T) : ((await response.json()) as T);
}

/** The message of anything thrown. */
export const errorMessage = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Calls `onEvent` for every event the daemon pushes, reconnecting when the connection drops. */
export function useEvents(onEvent: (event: DaemonEvent) => void): boolean {
  const [connected, setConnected] = useState(false);
  useEffect(() => {
    let socket: WebSocket | undefined;
    let retry: number | undefined;
    let stopped = false;
    let failures = 0;
    const connect = () => {
      const scheme = location.protocol === "https:" ? "wss" : "ws";
      socket = new WebSocket(`${scheme}://${location.host}/api/events?token=${encodeURIComponent(token ?? "")}`);
      let opened = false;
      socket.addEventListener("open", () => {
        opened = true;
        failures = 0;
        setConnected(true);
      });
      socket.addEventListener("message", (m) => onEvent(JSON.parse(m.data as string) as DaemonEvent));
      socket.addEventListener("close", () => {
        // A socket closed by the cleanup below says nothing about the connection that replaced it.
        if (stopped) return;
        setConnected(false);
        // A socket that never opened may have been refused for its token, which the browser doesn't say; a
        // request does, and a page that has lost its session stops trying.
        if (!opened) void get("status").catch(() => undefined);
        retry = window.setTimeout(() => {
          if (!useSession.getState().lost) connect();
        }, reconnectDelay(failures++));
      });
    };
    connect();
    return () => {
      stopped = true;
      window.clearTimeout(retry);
      socket?.close();
    };
  }, [onEvent]);
  return connected;
}
