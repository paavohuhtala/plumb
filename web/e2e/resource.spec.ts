import { expect, test } from "@playwright/test";
import { SCREEN, mockDaemon } from "./mock";

test.beforeEach(async ({ page }) => {
  await mockDaemon(page);
});

test("a texture opens on its image, with its size, format and mip levels", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => r.url().includes("/api/image") && asked.push(r.url()));
  await page.goto(`/resource?key=${encodeURIComponent("plumb:TXTR/1C0532FA/FF9696D7/D14C2A38")}#token=test`);
  const contents = page.getByRole("region", { name: "Contents" });
  await expect(contents.getByRole("button", { name: "Image" })).toHaveAttribute("aria-pressed", "true");
  await expect(contents).toContainText("64 × 32, DXT1");
  await expect(contents.getByRole("img", { name: "tv-screen" })).toBeVisible();
  await contents.getByRole("combobox", { name: "Mip level" }).selectOption("1");
  await expect.poll(() => asked.some((u) => u.includes("mip=1"))).toBe(true);
  await contents.getByRole("button", { name: "2×" }).click();
  await expect(contents.getByRole("img", { name: "tv-screen" })).toHaveAttribute("width", "64");
});

test("a material shows its textures as thumbnails that open them, and its properties", async ({ page }) => {
  await page.goto(`/resource?key=${encodeURIComponent("plumb:TXMT/1C0532FA/FF9696D7/1")}#token=test`);
  const contents = page.getByRole("region", { name: "Contents" });
  await expect(contents.getByRole("button", { name: "Material" })).toHaveAttribute("aria-pressed", "true");
  await expect(contents).toContainText("StandardMaterial");
  const textures = contents.getByRole("region", { name: "Textures" });
  await expect(textures).toContainText("Base");
  await expect(textures).toContainText("Normal map");
  await expect(textures).toContainText("No resource");
  await expect(contents.getByRole("region", { name: "Properties" })).toContainText("1,0.5,0,1");
  await textures.getByRole("img", { name: "tv-screen" }).click();
  await expect(page).toHaveURL(new RegExp(encodeURIComponent(SCREEN)));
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
  const bytes = contents.getByRole("region", { name: "Bytes" });
  await expect(bytes).toContainText("00 00 80 3F".replaceAll(" ", ""));
  await expect(bytes).toContainText("Tuning");
  const values = contents.getByRole("region", { name: "Values at the cursor" });
  await expect(values).toContainText("1065353216 (0x3F800000)");
  await expect(values).toContainText("of 40 bytes");
  await bytes.getByText("3F", { exact: true }).click();
  await expect(values).toContainText("0x3 (3)");
  await page.keyboard.press("ArrowRight");
  await expect(values).toContainText("0x4 (4)");
  await expect(values).toContainText("84 (0x54)");
});
