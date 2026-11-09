// What the IDE does when something goes wrong: a view that throws, a list the daemon cut short, a lost session.
import { expect, test } from "./fixtures";
import { FIX, modDetail, referencesOf, tree } from "./mock";

test("a view that throws is replaced in its tab only, and retried", async ({ page, visit }) => {
  // A resource list with a hole in it breaks the package view while it renders.
  await page.route("**/api/entries?*", (route) => route.fulfill({ json: { total: 1, offset: 0, items: [null] } }));
  await visit({ view: "package", path: FIX, tab: "resources" });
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
  await visit({ view: "package", path: FIX, tab: "conflicts" });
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
  await visit({ view: "package", path: FIX, tab: "conflicts" });
  const shared = page.getByRole("region", { name: "Editors" }).getByRole("region", { name: "Shared with other mods" });
  await expect(shared.getByText("Every copy is identical to the one beneath.")).toBeVisible();
});

test("a list the daemon cut short says how much of it is shown", async ({ page, visit }) => {
  await page.route("**/api/entries?*", (route) => route.fulfill({ json: { total: 12345, offset: 0, items: [] } }));
  await visit({ view: "package", path: FIX, tab: "resources" });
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
  // Views still loading ask once each; after they have, queries aren't repeated for a token that stays refused.
  await page.waitForTimeout(1500);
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

test("references the daemon cut short say how many there are", async ({ page, visit }) => {
  await page.route("**/api/references?*", (route) =>
    route.fulfill({ json: { ...referencesOf(tree.key), more_incoming: 1201 } }),
  );
  await visit({ view: "resource", key: tree.uri });
  await page.getByRole("button", { name: "1 caller" }).click();
  const used = page.getByRole("region", { name: "Used by" });
  await expect(used.getByRole("heading", { name: "Used by 1,203" })).toBeVisible();
  await expect(used.getByText("First 2 of 1,203 references")).toBeVisible();
});

test("a tree's callers and runs cut short say so in the calls list", async ({ page, visit }) => {
  await page.route("**/api/tree?*", (route) => route.fulfill({ json: { ...tree, more: 7 } }));
  await visit({ view: "resource", key: tree.uri });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("button", { name: "Calls" }).click();
  await editors.getByRole("button", { name: "List" }).click();
  await expect(editors.getByRole("region", { name: "Run by" }).getByText("And 7 more callers and runs")).toBeVisible();
});

test("a search that fills the palette says it may have more", async ({ page, visit }) => {
  const hits = Array.from({ length: 40 }, (_, i) => ({
    key: `plumb:BCON/7F2785FB/${1000 + i}`,
    kind: "key",
    text: `Constants ${i}`,
    index: null,
    language: null,
    layer: "game",
    pack: "Base",
    rel: "Res/Objects/objects.package",
  }));
  await page.route("**/api/search?*", (route) => route.fulfill({ json: hits }));
  await visit({ view: "home" });
  await page.keyboard.press("Control+p");
  await page.keyboard.type("constants");
  const palette = page.getByRole("dialog", { name: "Go to anything" });
  await expect(palette.getByText("First 40 matches. Type more to narrow them.")).toBeVisible();
});

test("an index update that changed nothing leaves the page's data alone, and one that did refetches it", async ({
  page,
  visit,
}) => {
  let socket: { send: (message: string) => void } | undefined;
  await page.routeWebSocket(/\/api\/events/, (ws) => {
    socket = ws;
    ws.send(JSON.stringify({ type: "hello", version: "0.1.0" }));
  });
  let requests = 0;
  page.on("request", (r) => {
    if (new URL(r.url()).pathname === "/api/mods") requests++;
  });
  await visit({ view: "mods" });
  await expect(page.getByRole("region", { name: "Editors" }).getByText("tv-fix").first()).toBeVisible();
  expect(requests).toBe(1);

  socket!.send(JSON.stringify({ type: "indexed", layer: "user", read: 0, removed: 0 }));
  await page.waitForTimeout(600);
  expect(requests).toBe(1);

  socket!.send(JSON.stringify({ type: "indexed", layer: "user", read: 2, removed: 0 }));
  await expect.poll(() => requests).toBe(2);
});
