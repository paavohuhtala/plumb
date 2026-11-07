// Talking to the daemon: the session token, JSON requests and the event websocket.
import { useEffect, useState } from "react";
import type { DaemonEvent } from "./lib/events";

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
    const connect = () => {
      const scheme = location.protocol === "https:" ? "wss" : "ws";
      socket = new WebSocket(`${scheme}://${location.host}/api/events?token=${token}`);
      socket.addEventListener("open", () => setConnected(true));
      socket.addEventListener("message", (m) => onEvent(JSON.parse(m.data as string) as DaemonEvent));
      socket.addEventListener("close", () => {
        // A socket closed by the cleanup below says nothing about the connection that replaced it.
        if (stopped) return;
        setConnected(false);
        retry = window.setTimeout(connect, 2000);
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
