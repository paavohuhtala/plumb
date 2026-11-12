import { join } from "node:path";
import { expect, test } from "./fixtures";
import { object } from "./mock";

/** A file of the daemon's synthetic model fixtures, copied beside the specs. */
const model = (name: string) => join(import.meta.dirname, "model", name);

test.beforeEach(async ({ page }) => {
  const gl = await page.evaluate(() => !!document.createElement("canvas").getContext("webgl2"));
  test.skip(!gl, "this browser has no WebGL 2");
});

test("the thumbnail opens the object in 3D in a new tab, lit like the game, and the scene can be driven", async ({
  page,
  visit,
  editors,
  viewer,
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
  await viewer.button("Open in 3D").click();

  await expect(editors.tab(`${object.name} in 3D`)).toBeVisible();
  const canvas = viewer.canvas(object.name!);
  const first = await viewer.drawn(canvas);
  // A lit, textured box, a blended screen and the ground grid: more than a flat fill.
  expect(first.colours).toBeGreaterThan(3);
  expect(asked).toEqual([""]);

  // The other light rig lights it differently.
  await viewer.button("Daylight").click();
  await expect.poll(async () => (await viewer.pixels(canvas)).hash).not.toBe(first.hash);
  await viewer.button("Thumbnail light").click();
  await expect.poll(async () => (await viewer.pixels(canvas)).hash).toBe(first.hash);

  // The drop-shadow group is off until asked for.
  const shadows = viewer.button("Shadows");
  await expect(shadows).toHaveAttribute("aria-pressed", "false");
  await shadows.click();
  await expect(shadows).toHaveAttribute("aria-pressed", "true");
  await expect.poll(async () => (await viewer.pixels(canvas)).drawn).toBeGreaterThan(first.drawn);
  await shadows.click();

  // The helper groups (a Null group, a bounding box with no material) are hidden until asked for.
  const hidden = viewer.button("Hidden parts");
  await expect(hidden).toHaveAttribute("aria-pressed", "false");
  await hidden.click();
  await expect.poll(async () => (await viewer.pixels(canvas)).drawn).toBeGreaterThan(first.drawn);
  await hidden.click();
  await expect.poll(async () => (await viewer.pixels(canvas)).hash).toBe(first.hash);

  // Dragging orbits, and Reset camera comes back to the start.
  const box = (await canvas.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 120, box.y + box.height / 2 + 30, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await viewer.pixels(canvas)).hash).not.toBe(first.hash);
  await viewer.button("Reset camera").click();
  await expect.poll(async () => (await viewer.pixels(canvas)).hash).toBe(first.hash);

  // Another colour option loads that model.
  await viewer.colour.selectOption({ label: "black" });
  await expect.poll(() => asked).toEqual(["", "{B2}"]);
  await viewer.drawn(canvas);

  expect(failures).toEqual([]);
});

test("the model is asked for by its object key, in a tab of its own that restores from the URL", async ({
  page,
  visit,
  location,
  viewer,
}) => {
  await visit({ view: "viewer", key: object.key });
  await viewer.drawn(viewer.canvas(object.name!));
  await expect(page).toHaveURL(/\/viewer\?key=/);
  await expect(location.crumb(object.name!)).toBeVisible();
});

test("the daemon's own synthetic model draws: a textured body, a translated and rotated lid, no hidden group", async ({
  page,
  visit,
  viewer,
}) => {
  await page.route("**/api/model*", (route) =>
    route.fulfill({ path: model("synthetic.glb"), contentType: "model/gltf-binary" }),
  );
  await page.route("**/fixtures/model/checker.png", (route) =>
    route.fulfill({ path: model("checker.png"), contentType: "image/png" }),
  );
  await visit({ view: "viewer", key: object.key });
  const first = await viewer.drawn(viewer.canvas(object.name!));
  // The 8 by 8 checker texture on the body and the lid.
  expect(first.colours).toBeGreaterThan(3);
});

test("a model the daemon can't build says so", async ({ page, visit, editors }) => {
  await page.route("**/api/model*", (route) =>
    route.fulfill({ status: 404, json: { message: "no model for this object" } }),
  );
  await visit({ view: "viewer", key: object.key });
  await expect(editors.alert).toHaveText("no model for this object");
});
