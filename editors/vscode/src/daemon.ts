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

/** What the connection shows: offline and why, or online with the daemon's version and the layer it is indexing. */
export type State = { online: false; reason: string } | { online: true; version: string; indexing: Layer | undefined };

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

/** The status bar's text and tooltip for a state. */
export function label(state: State): { text: string; tooltip: string } {
  if (!state.online) return { text: "$(debug-disconnect) Plumb offline", tooltip: state.reason };
  if (state.indexing) return { text: "$(sync~spin) Plumb indexing", tooltip: `Indexing the ${state.indexing} index` };
  return { text: "$(check) Plumb", tooltip: `Connected to the Plumb ${state.version} daemon` };
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/**
 * Follows the daemon's events, calling `onState` as the connection changes and finding the
 * daemon again after it drops, since a restarted daemon listens on another port. Returns a
 * function that stops it.
 */
export function follow(locate: () => Promise<Daemon | undefined>, onState: (state: State) => void): () => void {
  let stopped = false;
  let socket: WebSocket | undefined;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let state: State = { online: false, reason: "Looking for the daemon" };
  const set = (s: State) => {
    state = s;
    onState(s);
  };
  const offline = (reason: string) => {
    set({ online: false, reason });
    if (!stopped) retry = setTimeout(() => void connect(), 2000);
  };
  const connect = async () => {
    let daemon: Daemon | undefined;
    try {
      daemon = await locate();
    } catch (e) {
      if (!stopped) offline(`plumb daemon status failed: ${message(e)}`);
      return;
    }
    if (stopped) return;
    if (!daemon) {
      offline("No daemon is running; opening a mod source starts one");
      return;
    }
    const at = `127.0.0.1:${daemon.port}`;
    try {
      socket = new WebSocket(`ws://${at}/api/events?token=${encodeURIComponent(daemon.token)}`);
    } catch (e) {
      offline(`Can't connect to the daemon's events at ${at}: ${message(e)}`);
      return;
    }
    let opened = false;
    socket.addEventListener("open", () => {
      opened = true;
    });
    socket.addEventListener("message", (m) => {
      if (typeof m.data === "string") set(next(state, JSON.parse(m.data) as Event));
    });
    socket.addEventListener("close", (e) => {
      if (stopped) return;
      offline(
        opened
          ? `The daemon at ${at} closed the events connection`
          : `Can't connect to the daemon's events at ${at} (${e.code}${e.reason ? ` ${e.reason}` : ""})`,
      );
    });
  };
  void connect();
  return () => {
    stopped = true;
    clearTimeout(retry);
    socket?.close();
  };
}
