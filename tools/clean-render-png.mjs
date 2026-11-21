// Cleans a PNG rendered by Blender for publishing. Blender tags its 8-bit sRGB renders with a cICP
// chunk, which Affinity reads as HDR and opens as 32-bit linear (the image then looks washed out),
// and with its own copy of the sRGB ICC profile, which Affinity converts on every import. The render
// also carries text metadata with the .blend file's local path. This keeps the pixels as they are,
// drops those chunks and leaves the plain sRGB chunk to say what the colours are.
//
//   node tools/clean-render-png.mjs <in.png> [out.png]     (without out.png, rewrites in.png)
import { readFileSync, writeFileSync } from "node:fs";

const [input, output = input] = process.argv.slice(2);
if (!input) {
  console.error("usage: node tools/clean-render-png.mjs <in.png> [out.png]");
  process.exit(2);
}

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const DROP = new Set(["cICP", "iCCP", "tEXt", "zTXt", "iTXt", "eXIf"]);

const data = readFileSync(input);
if (!data.subarray(0, 8).equals(SIGNATURE)) fail(`${input} is not a PNG`);

const kept = [SIGNATURE];
const dropped = [];
let hasSrgb = false;
for (let at = 8; at < data.length; ) {
  const length = data.readUInt32BE(at);
  const type = data.toString("latin1", at + 4, at + 8);
  const chunk = data.subarray(at, at + 12 + length);
  at += 12 + length;
  if (type === "sRGB") hasSrgb = true;
  if (type === "IDAT" && !hasSrgb) {
    // Perceptual rendering intent, as Blender writes it.
    kept.push(chunkOf("sRGB", Buffer.from([0])));
    hasSrgb = true;
  }
  if (DROP.has(type)) dropped.push(type);
  else kept.push(chunk);
}

writeFileSync(output, Buffer.concat(kept));
const summary = dropped.length ? `removed ${[...new Set(dropped)].join(", ")}` : "nothing to remove";
console.log(`${output}: ${summary}`);

function chunkOf(type, body) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(body.length, 0);
  head.write(type, 4, "latin1");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), body])), 0);
  return Buffer.concat([head, body, crc]);
}

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function fail(message) {
  console.error(message);
  process.exit(1);
}
