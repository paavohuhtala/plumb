// What the IDE does when something goes wrong: a view that throws, a list the daemon cut short, a lost session.
import { expect, test } from "./fixtures";
import { FIX, modDetail } from "./mock";

test("a view that throws is replaced in its tab only, and retried", async ({ page, visit }) => {
  // A resource list with a hole in it breaks the package view while it renders.
  await page.route("**/api/entries?*", (route) => route.fulfill({ json: { total: 1, offset: 0, items: [null] } }));
  await visit({ view: "package", path: FIX });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("alert")).toContainText("This tab stopped working");
  // The rest of the IDE is still there.
  await expect(page.getByRole("complementary", { name: "Inspector" })).toBeVisible();
  await expect(page.getByRole("complementary", { name: "Browser" })).toBeVisible();

  await page.unroute("**/api/entries?*");
  await editors.getByRole("button", { name: "Retry" }).click();
  await expect(editors.getByRole("alert")).toHaveCount(0);
  await expect(editors.getByRole("grid", { name: "Resources" })).toBeVisible();
});

test("a mod's keys cut short by the daemon aren't called identical", async ({ page, visit }) => {
  const detail = modDetail(FIX);
  const same = { ...detail.conflicts[1], same_as_beneath: true };
  // Four keys differ and one is identical, but only the identical one came back.
  await page.route("**/api/mods/package?*", (route) =>
    route.fulfill({
      json: {
        ...detail,
        conflicts: [same],
        more: { ...detail.more, conflicts: 4 },
        identical: { ...detail.identical, conflicts: 1 },
      },
    }),
  );
  await visit({ view: "mods", path: FIX });
  const shared = page.getByRole("region", { name: "Editors" }).getByRole("region", { name: "Shared with other mods" });
  await expect(shared.getByText("First 0 of 4")).toBeVisible();
  await expect(shared.getByText("Every copy is identical")).toHaveCount(0);
  await shared.getByRole("checkbox", { name: "Show 1 identical to the copy beneath" }).check();
  await expect(shared.getByText("First 1 of 5")).toBeVisible();
});

test("a mod whose keys all came back and are all identical is said to be", async ({ page, visit }) => {
  const detail = modDetail(FIX);
  const same = { ...detail.conflicts[1], same_as_beneath: true };
  await page.route("**/api/mods/package?*", (route) =>
    route.fulfill({ json: { ...detail, conflicts: [same], identical: { ...detail.identical, conflicts: 1 } } }),
  );
  await visit({ view: "mods", path: FIX });
  const shared = page.getByRole("region", { name: "Editors" }).getByRole("region", { name: "Shared with other mods" });
  await expect(shared.getByText("Every copy is identical to the one beneath.")).toBeVisible();
});

test("a list the daemon cut short says how much of it is shown", async ({ page, visit }) => {
  await page.route("**/api/entries?*", (route) => route.fulfill({ json: { total: 12345, offset: 0, items: [] } }));
  await visit({ view: "package", path: FIX });
  await expect(page.getByText("First 0 of 12,345 resources")).toBeVisible();
});

test("a lost session is said so once, not retried for ever", async ({ page, visit }) => {
  await visit({ view: "home" });
  await expect(page.getByRole("alert")).toHaveCount(0);
  // The daemon restarted with another token: every request is refused from now on.
  let requests = 0;
  await page.route("**/api/**", (route) => {
    requests++;
    return route.fulfill({ status: 401, json: { message: "unauthorized" } });
  });
  await page.reload();
  // The banner is the first alert; the views whose requests failed say the same in their own places.
  await expect(page.getByRole("alert").first()).toContainText("no longer accepts this page");
  // Queries aren't repeated for a token that stays refused.
  const settled = requests;
  await page.waitForTimeout(1500);
  expect(requests).toBe(settled);
});

test("the token is encoded in the event stream's address", async ({ page }) => {
  const urls: string[] = [];
  await page.routeWebSocket(/\/api\/events/, (ws) => {
    urls.push(ws.url());
  });
  await page.goto("/#token=a%20b%26c");
  await expect.poll(() => urls.length).toBeGreaterThan(0);
  expect(new URL(urls[0]).searchParams.get("token")).toBe("a b&c");
  expect(urls[0]).toContain("token=a%20b%26c");
});
