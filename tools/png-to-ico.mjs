// Packs square PNGs into one .ico, each kept byte for byte as its own size, so hand-tuned small
// icons reach the file unchanged instead of being resampled from a large one.
//
//   node tools/png-to-ico.mjs <out.ico> <in.png>...
//   node tools/png-to-ico.mjs web/public/favicon.ico design/brand/plumbed-mark-{16,32,48}px.png
import { readFileSync, writeFileSync } from "node:fs";

const [out, ...inputs] = process.argv.slice(2);
if (!out || inputs.length === 0) {
  console.error("usage: node tools/png-to-ico.mjs <out.ico> <in.png>...");
  process.exit(2);
}

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const images = inputs.map((path) => {
  const data = readFileSync(path);
  if (!data.subarray(0, 8).equals(PNG) || data.toString("latin1", 12, 16) !== "IHDR") {
    fail(`${path} is not a PNG`);
  }
  const width = data.readUInt32BE(16);
  const height = data.readUInt32BE(20);
  if (width !== height) fail(`${path} is ${width}×${height}; icon images must be square`);
  if (width > 256) fail(`${path} is ${width}×${height}; icon images are at most 256×256`);
  return { path, size: width, data };
});

const sizes = new Set();
for (const { path, size } of images) {
  if (sizes.has(size)) fail(`${path}: more than one ${size}×${size} image`);
  sizes.add(size);
}
images.sort((a, b) => a.size - b.size);

// ICONDIR, one 16-byte ICONDIRENTRY per image, then the PNG data in the same order.
const header = Buffer.alloc(6 + 16 * images.length);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(images.length, 4);
let offset = header.length;
images.forEach(({ size, data }, i) => {
  const entry = 6 + 16 * i;
  header.writeUInt8(size === 256 ? 0 : size, entry);
  header.writeUInt8(size === 256 ? 0 : size, entry + 1);
  header.writeUInt8(0, entry + 2);
  header.writeUInt8(0, entry + 3);
  header.writeUInt16LE(1, entry + 4);
  header.writeUInt16LE(32, entry + 6);
  header.writeUInt32LE(data.length, entry + 8);
  header.writeUInt32LE(offset, entry + 12);
  offset += data.length;
});

writeFileSync(out, Buffer.concat([header, ...images.map((image) => image.data)]));
console.log(`${out}: ${images.map((image) => `${image.size}×${image.size}`).join(", ")}`);

function fail(message) {
  console.error(message);
  process.exit(1);
}
