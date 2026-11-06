import { expect, test } from "@playwright/test";
import { mockDaemon } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("the Lua API lists functions by owner, and a function shows in the inspector", async ({ page }) => {
  await page.goto("/#token=test");
  const browser = page.getByRole("region", { name: "Lua API" });
  await browser.getByRole("button", { name: "Lua API" }).click();
  await browser.getByRole("button", { name: "Expand Classes" }).click();
  await browser.getByRole("button", { name: /^Inventory/ }).click();
  await expect(page).toHaveURL(/\/lua\?at=Inventory$/);

  const editors = page.getByRole("region", { name: "Editors" });
  const inventory = editors.getByRole("region", { name: "Inventory" });
  await expect(inventory).toContainText("Inventory.new()");
  await expect(inventory).toContainText("Inventory:getCount(...) -> any");
  await expect(inventory).toContainText("kMaxTokens");

  const globals = editors.getByRole("region", { name: "Globals" });
  await globals.getByRole("button", { name: /SetTemp\(p1: integer, p2: number\)/ }).click();
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "SetTemp" })).toBeVisible();
  await expect(inspector).toContainText("frame write: writes the running stack frame");
  await expect(inspector).toContainText("temp index out of range");

  await editors.getByRole("searchbox", { name: "Filter functions" }).fill("snow");
  await expect(editors.getByRole("region", { name: "nWorld" })).toContainText("nWorld.GetSnowLevel(...) -> any");
  await expect(globals).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(editors.getByRole("searchbox", { name: "Filter functions" })).toHaveValue("");
  await expect(globals).toBeVisible();
});

test("a function's id opens the API at it, picked", async ({ page }) => {
  await page.goto(`/lua?at=${encodeURIComponent("plumb:lua/GetTemp")}#token=test`);
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "GetTemp" })).toBeVisible();
  await expect(inspector).toContainText("vm");
  await expect(page.getByRole("tab", { name: "Lua API" })).toBeVisible();
});
