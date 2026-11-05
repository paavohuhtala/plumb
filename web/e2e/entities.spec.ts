import { expect, test } from "@playwright/test";
import { mockDaemon, object, tree } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

const open = (key: string) => `/resource?key=${encodeURIComponent(key)}#token=test`;

test("an object page shows its catalog entry and interactions, and opens their trees", async ({ page }) => {
  await page.goto(open(object.uri));
  await expect(page.getByRole("heading", { name: object.name! })).toBeVisible();
  await expect(page.getByText("§500")).toBeVisible();
  await expect(page.getByText("TelevisionGlobals")).toBeVisible();
  const row = page.getByRole("row", { name: /Watch/ });
  await row.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(page).toHaveURL(/BHAV%2F7F92832C%2F2010/);
  await expect(page.getByRole("heading", { name: tree.name! })).toBeVisible();
});

test("a tree page shows its code, names and call trees", async ({ page }) => {
  await page.goto(open(tree.uri));
  await expect(page.getByText("2 (channel, timer)")).toBeVisible();
  await expect(page.locator("pre.code")).toContainText("call global 0x0118");
  await expect(page.locator("ul.calls")).toContainText('"Watch" action');
  await page.getByRole("button", { name: "Callees" }).click();
  await expect(page.locator("ul.calls")).toContainText("private 0x1001 of the running object");
  await page.locator("ul.calls").getByRole("button", { name: "Idle" }).click();
  await expect(page).toHaveURL(/BHAV%2F7FD46CD0%2F118/);
});
