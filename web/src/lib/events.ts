// The daemon's event stream: the connection state and a log of recent events for the Output panel.
import { create } from "zustand";
import type { AgentEvent } from "../api/AgentEvent";
import type { Event } from "../api/Event";

/** What the daemon pushes: its own events, and the agents' when the stream asks for them. */
export type DaemonEvent = Event | AgentEvent;

export type LoggedEvent = { id: number; at: Date; event: DaemonEvent };

type Events = {
  connected: boolean;
  log: LoggedEvent[];
  add: (event: DaemonEvent) => void;
  setConnected: (connected: boolean) => void;
};

let serial = 0;

export const useDaemonEvents = create<Events>()((set) => ({
  connected: false,
  log: [],
  add: (event) => set((s) => ({ log: [...s.log.slice(-199), { id: serial++, at: new Date(), event }] })),
  setConnected: (connected) => set({ connected }),
}));

const layer = (l: string) => (l === "game" ? "Game" : "User content");

export function describe(e: DaemonEvent): string {
  switch (e.type) {
    case "hello":
      return `Connected to plumb ${e.version}`;
    case "indexing":
      return `${layer(e.layer)}: indexing`;
    case "indexed":
      return `${layer(e.layer)}: indexed, ${e.read} packages read, ${e.removed} removed`;
    case "index_failed":
      return `${layer(e.layer)}: indexing failed: ${e.message}`;
    case "annotated":
      return `Annotated ${e.tree}`;
    case "game_changed":
      return e.processes.length ? `Game running, process ${e.processes.join(", ")}` : "No game running";
    case "resync":
      return "Missed events, reloading";
    case "agent":
      if (e.status === "called") return `${e.client_name} called ${e.tool ?? "a tool"}${e.uri ? ` on ${e.uri}` : ""}`;
      return `${e.client_name} ${e.status}`;
  }
}
