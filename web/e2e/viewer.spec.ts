import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { object } from "./mock";

/** A file of the daemon's synthetic model fixtures, copied beside the specs. */
const model = (name: string) => join(import.meta.dirname, "model", name);

/** What the scene's canvas holds: how many pixels are drawn and a hash of them, read back from the GL buffer. */
const pixels = (canvas: Locator) =>
  canvas.evaluate((el) => {
    const c = el as HTMLCanvasElement;
    const copy = document.createElement("canvas");
    copy.width = c.width;
    copy.height = c.height;
    const ctx = copy.getContext("2d")!;
    ctx.drawImage(c, 0, 0);
    const data = ctx.getImageData(0, 0, c.width, c.height).data;
    let lit = 0;
    let hash = 0;
    const colours = new Set<number>();
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] > 0) {
        lit++;
        colours.add((data[i] << 16) | (data[i + 1] << 8) | data[i + 2]);
      }
      hash = (hash * 31 + data[i] + data[i + 1] * 3 + data[i + 2] * 7 + data[i + 3] * 11) | 0;
    }
    return { drawn: lit, hash, colours: colours.size, size: [c.width, c.height] };
  });

/** Waits for a model to show: the canvas has drawn pixels, and the loading note has gone. */
async function drawn(page: Page, canvas: Locator) {
  await expect(page.getByText("Loading", { exact: true })).toHaveCount(0);
  await expect.poll(async () => (await pixels(canvas)).drawn).toBeGreaterThan(500);
  return pixels(canvas);
}

test.beforeEach(async ({ page }) => {
  const gl = await page.evaluate(() => !!document.createElement("canvas").getContext("webgl2"));
  test.skip(!gl, "this browser has no WebGL 2");
});

test("the thumbnail opens the object in 3D in a new tab, lit like the game, and the scene can be driven", async ({
  page,
  visit,
}) => {
  const failures: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error" || m.type() === "warning") failures.push(m.text());
  });
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.url().includes("/api/model")) asked.push(new URL(r.url()).searchParams.get("colour") ?? "");
  });
  await visit({ view: "resource", key: object.key });
  await page.getByRole("button", { name: "Open in 3D" }).click();

  const tab = page.getByRole("tab", { name: `${object.name} in 3D` });
  await expect(tab).toBeVisible();
  const canvas = page.getByRole("img", { name: `${object.name} in 3D` });
  const first = await drawn(page, canvas);
  // A lit, textured box, a blended screen and the ground grid: more than a flat fill.
  expect(first.colours).toBeGreaterThan(3);
  expect(asked).toEqual([""]);

  // The other light rig lights it differently.
  await page.getByRole("button", { name: "Daylight" }).click();
  await expect.poll(async () => (await pixels(canvas)).hash).not.toBe(first.hash);
  await page.getByRole("button", { name: "Thumbnail light" }).click();
  await expect.poll(async () => (await pixels(canvas)).hash).toBe(first.hash);

  // The drop-shadow group is off until asked for.
  const shadows = page.getByRole("button", { name: "Shadows" });
  await expect(shadows).toHaveAttribute("aria-pressed", "false");
  await shadows.click();
  await expect(shadows).toHaveAttribute("aria-pressed", "true");
  await expect.poll(async () => (await pixels(canvas)).drawn).toBeGreaterThan(first.drawn);
  await shadows.click();

  // The helper groups (a Null group, a bounding box with no material) are hidden until asked for.
  const hidden = page.getByRole("button", { name: "Hidden parts" });
  await expect(hidden).toHaveAttribute("aria-pressed", "false");
  await hidden.click();
  await expect.poll(async () => (await pixels(canvas)).drawn).toBeGreaterThan(first.drawn);
  await hidden.click();
  await expect.poll(async () => (await pixels(canvas)).hash).toBe(first.hash);

  // Dragging orbits, and Reset camera comes back to the start.
  const box = (await canvas.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 120, box.y + box.height / 2 + 30, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await pixels(canvas)).hash).not.toBe(first.hash);
  await page.getByRole("button", { name: "Reset camera" }).click();
  await expect.poll(async () => (await pixels(canvas)).hash).toBe(first.hash);

  // Another colour option loads that model.
  await page.getByRole("combobox", { name: "Colour" }).selectOption({ label: "black" });
  await expect.poll(() => asked).toEqual(["", "{B2}"]);
  await drawn(page, canvas);

  expect(failures).toEqual([]);
});

test("the model is asked for by its object key, in a tab of its own that restores from the URL", async ({
  page,
  visit,
}) => {
  await visit({ view: "viewer", key: object.key });
  const canvas = page.getByRole("img", { name: `${object.name} in 3D` });
  await drawn(page, canvas);
  await expect(page).toHaveURL(/\/viewer\?key=/);
  await expect(
    page.getByRole("navigation", { name: "Location" }).getByRole("button", { name: object.name! }),
  ).toBeVisible();
});

test("the daemon's own synthetic model draws: a textured body, a translated and rotated lid, no hidden group", async ({
  page,
  visit,
}) => {
  await page.route("**/api/model*", (route) =>
    route.fulfill({ path: model("synthetic.glb"), contentType: "model/gltf-binary" }),
  );
  await page.route("**/fixtures/model/checker.png", (route) =>
    route.fulfill({ path: model("checker.png"), contentType: "image/png" }),
  );
  await visit({ view: "viewer", key: object.key });
  const canvas = page.getByRole("img", { name: `${object.name} in 3D` });
  const first = await drawn(page, canvas);
  // The 8 by 8 checker texture on the body and the lid.
  expect(first.colours).toBeGreaterThan(3);
});

test("a model the daemon can't build says so", async ({ page, visit }) => {
  await page.route("**/api/model*", (route) =>
    route.fulfill({ status: 404, json: { message: "no model for this object" } }),
  );
  await visit({ view: "viewer", key: object.key });
  await expect(page.getByRole("alert")).toHaveText("no model for this object");
});
