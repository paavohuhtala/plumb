// End-to-end tests of the web UI against a mocked API (e2e/mock.ts), in the system's Edge.
import { defineConfig } from "@playwright/test";

const port = 5179;

export default defineConfig({
  testDir: "e2e",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    channel: "msedge",
  },
  webServer: {
    command: `pnpm exec vite --port ${port} --strictPort --host 127.0.0.1`,
    url: `http://127.0.0.1:${port}`,
    // No daemon: every request is answered by the page's mocks.
    env: { PLUMB_DAEMON_FILE: "none" },
    reuseExistingServer: false,
  },
});
