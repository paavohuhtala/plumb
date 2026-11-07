// Whether the daemon still accepts this page's token. A restarted daemon has a new one, after which every request
// answers 401 and only opening the page again with `plumb ide` helps.
import { create } from "zustand";

export const useSession = create<{ lost: boolean; lose: () => void }>()((set) => ({
  lost: false,
  lose: () => set({ lost: true }),
}));

/** Milliseconds to wait before reconnection attempt `attempt` (0 for the first): doubling from a second to half a minute. */
export const reconnectDelay = (attempt: number) => Math.min(30_000, 1000 * 2 ** attempt);
