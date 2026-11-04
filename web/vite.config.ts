// Development: Vite serves the UI with hot reload and forwards API, event and MCP requests to the
// running daemon, whose port it reads from the daemon file on every request, so a restarted daemon
// needs no restart here (`plumb ide --dev` prints the URL with the session token).
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { defineConfig, type ProxyOptions } from "vite";
import react from "@vitejs/plugin-react";

/** The daemon file: $PLUMB_DAEMON_FILE, or the most recently written one in the user cache. */
function daemonFile(): string | undefined {
  if (process.env.PLUMB_DAEMON_FILE) return process.env.PLUMB_DAEMON_FILE;
  const dir = join(process.env.LOCALAPPDATA ?? join(process.env.HOME ?? "", ".cache"), "plumb");
  try {
    return readdirSync(dir)
      .filter((f) => f.endsWith(".daemon.json"))
      .map((f) => join(dir, f))
      .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
  } catch {
    return undefined;
  }
}

function daemon(): string {
  const file = daemonFile();
  if (!file) return "http://127.0.0.1:1";
  const { port } = JSON.parse(readFileSync(file, "utf8")) as { port: number };
  return `http://127.0.0.1:${port}`;
}

/** Proxy options that follow the daemon to its current port: the proxy reads `target` from the
 * options it was created with on every request, and `bypass` runs before each one. */
function forward(ws: boolean): ProxyOptions {
  let live: ProxyOptions | undefined;
  return {
    target: daemon(),
    changeOrigin: true,
    ws,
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
    proxy: {
      "/api": forward(true),
      "/mcp": forward(false),
    },
  },
});
