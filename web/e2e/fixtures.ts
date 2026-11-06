// The tests' fixtures: every page talks to the mocked daemon, and `visit` opens a route with the session token.
import { test as base } from "@playwright/test";
import { href, type Route } from "../src/route";
import { mockDaemon } from "./mock";

export const test = base.extend<{ visit: (route: Route) => Promise<void> }>({
  page: async ({ page }, use) => {
    await mockDaemon(page);
    await use(page);
  },
  visit: async ({ page }, use) => {
    await use(async (route) => {
      await page.goto(`${href(route)}#token=test`);
    });
  },
});

export { expect } from "@playwright/test";
