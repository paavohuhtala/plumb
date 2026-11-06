// The connection to the Plumb daemon: where it listens, from `plumb daemon status --json`, and
// the events it pushes. `plumb lsp` starts the daemon when none runs.

import { execFile } from "node:child_process";

import type { Event } from "@api/Event";
import type { Layer } from "@api/Layer";

/** What `plumb daemon status --json` prints for a running daemon. */
export interface Daemon {
  port: number;
  token: string;
  pid: number;
  version: string;
  build: string;
}

/** The daemon in `plumb daemon status --json`'s output, or `undefined` when none runs. */
export function parseStatus(stdout: string): Daemon | undefined {
  const value: unknown = JSON.parse(stdout);
  if (value === null || typeof value !== "object") return undefined;
  const d = value as Partial<Daemon>;
  if (typeof d.port !== "number" || typeof d.token !== "string") return undefined;
  return d as Daemon;
}

function run(plumb: string, args: string[], cwd: string | undefined): Promise<string> {
  return new Promise((resolve, reject) => {
    execFile(plumb, args, { cwd, windowsHide: true }, (error, stdout, stderr) => {
      if (error) reject(new Error(stderr.trim() || error.message));
      else resolve(stdout);
    });
  });
}

/** The running daemon, if any. */
export async function find(plumb: string, cwd: string | undefined): Promise<Daemon | undefined> {
  return parseStatus(await run(plumb, ["daemon", "status", "--json"], cwd));
}

/** What the connection shows: offline, or online with the daemon's version and the layer it is indexing. */
export type State = { online: false } | { online: true; version: string; indexing: Layer | undefined };

/** The state after `event`. */
export function next(state: State, event: Event): State {
  if (event.type === "hello") return { online: true, version: event.version, indexing: undefined };
  if (!state.online) return state;
  switch (event.type) {
    case "indexing":
      return { ...state, indexing: event.layer };
    case "indexed":
    case "index_failed":
      return { ...state, indexing: undefined };
    default:
      return state;
  }
}

/**
 * Follows the daemon's events, calling `onState` as the connection changes and finding the
 * daemon again after it drops, since a restarted daemon listens on another port. Returns a
 * function that stops it.
 */
export function follow(locate: () => Promise<Daemon | undefined>, onState: (state: State) => void): () => void {
  let stopped = false;
  let socket: WebSocket | undefined;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let state: State = { online: false };
  const set = (s: State) => {
    state = s;
    onState(s);
  };
  const again = () => {
    if (!stopped) retry = setTimeout(connect, 2000);
  };
  const connect = async () => {
    let daemon: Daemon | undefined;
    try {
      daemon = await locate();
    } catch {
      daemon = undefined;
    }
    if (stopped) return;
    if (!daemon) {
      set({ online: false });
      again();
      return;
    }
    socket = new WebSocket(`ws://127.0.0.1:${daemon.port}/api/events?token=${encodeURIComponent(daemon.token)}`);
    socket.addEventListener("message", (m) => {
      if (typeof m.data === "string") set(next(state, JSON.parse(m.data) as Event));
    });
    socket.addEventListener("close", () => {
      if (stopped) return;
      set({ online: false });
      again();
    });
  };
  void connect();
  return () => {
    stopped = true;
    clearTimeout(retry);
    socket?.close();
  };
}
