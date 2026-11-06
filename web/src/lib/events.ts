// The daemon's event stream: the connection state and a log of recent events for the Output panel.
import { create } from "zustand";
import type { Event } from "../api/Event";

export type LoggedEvent = { id: number; at: Date; event: Event };

type Events = {
  connected: boolean;
  log: LoggedEvent[];
  add: (event: Event) => void;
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

export function describe(e: Event): string {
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
  }
}
