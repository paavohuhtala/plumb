// Development: Vite serves the UI with hot reload and forwards API, event and MCP requests to the
// running daemon, whose port it reads from the daemon file on every request, so a restarted daemon
// needs no restart here (`plumb ide --dev` prints the URL with the session token).
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { ProxyOptions } from "vite";
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

/** The daemon file: $PLUMB_DAEMON_FILE, or the most recently written one in the user cache. */
function daemonFile(): string | undefined {
  if (process.env.PLUMB_DAEMON_FILE) return process.env.PLUMB_DAEMON_FILE;
  const dir = join(process.env.LOCALAPPDATA ?? join(process.env.HOME ?? "", ".cache"), "plumb");
  try {
    return readdirSync(dir)
      .filter((f) => f.endsWith(".daemon.json"))
      .map((f) => join(dir, f))
      .toSorted((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
  } catch {
    return undefined;
  }
}

/** The running daemon's address; one nothing listens on when there is no daemon file. */
function daemon(): string {
  const file = daemonFile();
  try {
    const { port } = JSON.parse(readFileSync(file ?? "", "utf8")) as { port: number };
    return `http://127.0.0.1:${port}`;
  } catch {
    return "http://127.0.0.1:1";
  }
}

/** Proxy options that follow the daemon to its current port: the proxy reads `target` from the
 * options it was created with on every request, and `bypass` runs before each one. */
function forward(ws: boolean): ProxyOptions {
  let live: ProxyOptions | undefined;
  return {
    target: daemon(),
    changeOrigin: true,
    ws,
    // The daemon takes websockets from its own origin only.
    rewriteWsOrigin: ws,
    configure: (_proxy, options) => {
      live = options;
    },
    bypass: () => {
      if (live) live.target = daemon();
    },
  };
}

export default defineConfig({
  plugins: [react()],
  server: {
    // The Documentation view bundles references from the repo's docs/, beside web/.
    fs: { allow: [".", "../docs"] },
    proxy: {
      "/api": forward(true),
      "/mcp": forward(false),
    },
  },
  // Unit tests sit next to the code they test; e2e/ is Playwright's.
  test: {
    include: ["src/**/*.test.{ts,tsx}"],
    environment: "happy-dom",
  },
});
