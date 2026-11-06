import { expect, test } from "@playwright/test";
import { mockDaemon } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("a resource shows its text form, or its bytes with the values at the cursor", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent("plumb:BCON/7F2785FB/1001")}#token=test`);
  const contents = page.getByRole("region", { name: "Contents" });
  await expect(contents).toContainText("values = [1, 3]");
  const inspector = page.getByRole("complementary", { name: "Inspector" });
  await expect(inspector.getByRole("heading", { name: "BCON" })).toBeVisible();
  await expect(inspector).toContainText("SP9, Res/Objects");
  await expect(inspector).toContainText("TOML");
  await contents.getByRole("button", { name: "Bytes" }).click();
  const bytes = contents.getByLabel("Bytes");
  await expect(bytes).toContainText("00 00 80 3F".replaceAll(" ", ""));
  await expect(bytes).toContainText("Tuning");
  const values = contents.getByLabel("Values at the cursor");
  await expect(values).toContainText("1065353216 (0x3F800000)");
  await expect(values).toContainText("of 40 bytes");
  await bytes.getByText("3F", { exact: true }).click();
  await expect(values).toContainText("0x3 (3)");
  await page.keyboard.press("ArrowRight");
  await expect(values).toContainText("0x4 (4)");
  await expect(values).toContainText("84 (0x54)");
});
