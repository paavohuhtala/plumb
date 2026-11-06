import { fileURLToPath } from "node:url";

import { defineConfig } from "vitest/config";

export default defineConfig({
  resolve: { alias: { "@api": fileURLToPath(new URL("../../web/src/api", import.meta.url)) } },
});
