// Talking to the daemon: the session token, JSON requests and the event websocket.
import { useEffect, useState } from "react";
import type { Event } from "./api/Event";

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

export async function get<T>(
  path: string,
  params: Record<string, string | number | boolean | undefined> = {},
): Promise<T> {
  const query = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v !== undefined) query.set(k, String(v));
  const response = await fetch(`/api/${path}?${query}`, { headers: { Authorization: `Bearer ${token}` } });
  if (!response.ok) {
    const body = (await response.json().catch(() => null)) as { message?: string } | null;
    throw new ApiFailure(body?.message ?? response.statusText, response.status);
  }
  return (await response.json()) as T;
}

/** A binary answer, such as a resource's decompressed bytes. */
export async function getBytes(
  path: string,
  params: Record<string, string | number | boolean | undefined> = {},
): Promise<ArrayBuffer> {
  const query = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v !== undefined) query.set(k, String(v));
  const response = await fetch(`/api/${path}?${query}`, { headers: { Authorization: `Bearer ${token}` } });
  if (!response.ok) {
    const body = (await response.json().catch(() => null)) as { message?: string } | null;
    throw new ApiFailure(body?.message ?? response.statusText, response.status);
  }
  return response.arrayBuffer();
}

/** Sends `body` as JSON to an operation of the daemon's. */
export async function post<T>(path: string, body: unknown): Promise<T> {
  const response = await fetch(`/api/${path}`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    const failure = (await response.json().catch(() => null)) as { message?: string } | null;
    throw new ApiFailure(failure?.message ?? response.statusText, response.status);
  }
  return response.status === 204 ? (undefined as T) : ((await response.json()) as T);
}

/** Calls `onEvent` for every event the daemon pushes, reconnecting when the connection drops. */
export function useEvents(onEvent: (event: Event) => void): boolean {
  const [connected, setConnected] = useState(false);
  useEffect(() => {
    let socket: WebSocket | undefined;
    let retry: number | undefined;
    let stopped = false;
    const connect = () => {
      const scheme = location.protocol === "https:" ? "wss" : "ws";
      socket = new WebSocket(`${scheme}://${location.host}/api/events?token=${token}`);
      socket.addEventListener("open", () => setConnected(true));
      socket.addEventListener("message", (m) => onEvent(JSON.parse(m.data as string) as Event));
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
