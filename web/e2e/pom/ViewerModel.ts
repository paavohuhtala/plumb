import { expect, type Locator } from "@playwright/test";
import type { EditorsModel } from "./EditorsModel";

export type Pixels = { drawn: number; hash: number; colours: number; size: number[] };

/** An object in 3D: a canvas named `<object> in 3D` with the scene's controls beside it. The canvas is read back
 *  from its GL buffer to tell what is drawn. */
export class ViewerModel {
  readonly locator: Locator;
  readonly colour: Locator;

  constructor(editors: EditorsModel) {
    this.locator = editors.locator;
    this.colour = this.locator.getByRole("combobox", { name: "Colour" });
  }

  canvas(object: string): Locator {
    return this.locator.page().getByRole("img", { name: `${object} in 3D` });
  }

  button(name: string): Locator {
    return this.locator.page().getByRole("button", { name });
  }

  /** What the canvas holds: how many pixels are drawn, a hash of them and how many colours. */
  pixels(canvas: Locator): Promise<Pixels> {
    return canvas.evaluate((el) => {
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
  }

  /** Waits for a model to show: the canvas has drawn pixels, and the loading note has gone. */
  async drawn(canvas: Locator): Promise<Pixels> {
    await expect(this.locator.page().getByText("Loading", { exact: true })).toHaveCount(0);
    await expect.poll(async () => (await this.pixels(canvas)).drawn).toBeGreaterThan(500);
    return this.pixels(canvas);
  }
}
