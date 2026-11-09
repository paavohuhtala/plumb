// The accessibility pass: axe over each main view, in the light and the dark theme. A rule that is wrong about a
// view is turned off below with the reason.
import { AxeBuilder } from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import type { Route } from "../src/route";
import { expect, test } from "./fixtures";
import { FIX, object, tree } from "./mock";

const VIEWS: [string, Route][] = [
  ["home", { view: "home" }],
  ["catalog", { view: "catalog", path: "buy" }],
  ["floors", { view: "catalog", path: "build/floors" }],
  ["floor record", { view: "resource", key: "plumb:CCA8E925/4C8CC5C0/14" }],
  ["object", { view: "resource", key: object.uri }],
  ["3D", { view: "viewer", key: object.key }],
  ["tree code", { view: "resource", key: tree.key }],
  ["tree graph", { view: "resource", key: tree.key, part: "graph" }],
  ["package", { view: "package", path: FIX }],
  ["package resources", { view: "package", path: FIX, tab: "resources" }],
  ["pack", { view: "pack", code: "SP9" }],
  ["pack files", { view: "pack", code: "SP9", tab: "files" }],
  ["mods", { view: "mods" }],
  ["conflicts", { view: "mods", show: "conflicts" }],
  ["mod conflicts guide", { view: "docs", page: "mod-conflicts" }],
  ["docs index", { view: "docs" }],
  ["docs page", { view: "docs", page: "formats/ttab" }],
  ["Lua API", { view: "lua" }],
];

/** The violations on the page, as `rule: targets` lines, so a failure says what and where. */
async function violations(page: Page): Promise<string[]> {
  const all = await new AxeBuilder({ page }).disableRules(["nested-interactive"]).analyze();
  // An editor tab holds its close button, out of the tab order (tabIndex -1) as the Workspace makes it; Delete closes
  // a focused tab. axe counts the button as focusable content all the same, so the rule skips the tabs.
  const nested = await new AxeBuilder({ page }).withRules(["nested-interactive"]).exclude("[data-tab-id]").analyze();
  return [...all.violations, ...nested.violations].map(
    (v) =>
      `${v.id} (${v.impact}): ${v.nodes
        .map((n) => n.target.join(" "))
        .slice(0, 5)
        .join(", ")}`,
  );
}

for (const scheme of ["light", "dark"] as const) {
  test.describe(`${scheme} theme`, () => {
    test.beforeEach(async ({ page }) => {
      await page.emulateMedia({ colorScheme: scheme });
    });

    for (const [name, route] of VIEWS) {
      test(`the ${name} view has no accessibility violations`, async ({ page, visit }) => {
        await visit(route);
        await expect(page.locator("[aria-busy]")).toHaveCount(0);
        await page.waitForLoadState("networkidle");
        expect(await violations(page)).toEqual([]);
      });
    }

    test("the palette has no accessibility violations", async ({ page, visit }) => {
      await visit({ view: "home" });
      await page.keyboard.press("Control+p");
      const palette = page.getByRole("dialog", { name: "Go to anything" });
      await expect(palette).toBeVisible();
      await page.keyboard.type("watch");
      await expect(palette.getByRole("option").filter({ hasText: "Interaction - Watch" })).toBeVisible();
      expect(await violations(page)).toEqual([]);
    });
  });
}
