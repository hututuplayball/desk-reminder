import { writeFileSync, mkdirSync } from "node:fs";
import { deflateSync } from "node:zlib";

const SS = 8;

function inRounded(x, y, x0, y0, x1, y1, r) {
  if (x < x0 || x > x1 || y < y0 || y > y1) return false;
  r = Math.min(r, (x1 - x0) / 2, (y1 - y0) / 2);
  const cx = Math.min(Math.max(x, x0 + r), x1 - r);
  const cy = Math.min(Math.max(y, y0 + r), y1 - r);
  const dx = x - cx, dy = y - cy;
  return dx * dx + dy * dy <= r * r;
}
const inSquare = (x, y) => inRounded(x, y, 0, 0, 1, 1, 0.22);
const d2 = (x, y, cx, cy) => (x - cx) * (x - cx) + (y - cy) * (y - cy);
function inBell(x, y) {
  if (d2(x, y, 0.5, 0.275) <= 0.04 * 0.04) return true;
  if (d2(x, y, 0.5, 0.46) <= 0.19 * 0.19) return true;
  if (x >= 0.31 && x <= 0.69 && y >= 0.46 && y <= 0.63) return true;
  if (inRounded(x, y, 0.265, 0.6, 0.735, 0.665, 0.033)) return true;
  if (d2(x, y, 0.5, 0.735) <= 0.05 * 0.05) return true;
  return false;
}
function gradient(t) {
  const top = [0x5c, 0x87, 0xff], bot = [0x3d, 0x68, 0xe8];
  return top.map((v, i) => v + (bot[i] - v) * t);
}
function render(size) {
  const px = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let inside = 0, bell = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const fx = (x + (sx + 0.5) / SS) / size;
          const fy = (y + (sy + 0.5) / SS) / size;
          if (!inSquare(fx, fy)) continue;
          inside++;
          if (inBell(fx, fy)) bell++;
        }
      }
      if (inside === 0) continue;
      const i = (y * size + x) * 4;
      const [br, bg, bb] = gradient((y + 0.5) / size);
      const w = bell / inside;
      px[i] = Math.round(br + (255 - br) * w);
      px[i + 1] = Math.round(bg + (255 - bg) * w);
      px[i + 2] = Math.round(bb + (255 - bb) * w);
      px[i + 3] = Math.round((inside / (SS * SS)) * 255);
    }
  }
  return px;
}
function icoEntry(size) {
  const rgba = render(size);
  const xorSize = size * size * 4;
  const andStride = ((size + 31) >> 5) << 2;
  const andSize = andStride * size;
  const buf = Buffer.alloc(40 + xorSize + andSize);
  buf.writeUInt32LE(40, 0);
  buf.writeInt32LE(size, 4);
  buf.writeInt32LE(size * 2, 8);
  buf.writeUInt16LE(1, 12);
  buf.writeUInt16LE(32, 14);
  buf.writeUInt32LE(0, 16);
  buf.writeUInt32LE(xorSize + andSize, 20);
  let off = 40;
  for (let y = size - 1; y >= 0; y--) {
    for (let x = 0; x < size; x++) {
      const i = (y * size + x) * 4;
      buf[off++] = rgba[i + 2];
      buf[off++] = rgba[i + 1];
      buf[off++] = rgba[i];
      buf[off++] = rgba[i + 3];
    }
  }
  for (let y = size - 1; y >= 0; y--) {
    const row = off;
    for (let x = 0; x < size; x++) {
      if (rgba[(y * size + x) * 4 + 3] === 0) buf[row + (x >> 3)] |= 0x80 >> (x & 7);
    }
    off += andStride;
  }
  return buf;
}

const sizes = [16, 24, 32, 48, 64, 128, 256];
const images = sizes.map((s) => ({ s, data: icoEntry(s) }));
const header = Buffer.alloc(6 + 16 * images.length);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(images.length, 4);
let offset = header.length;
images.forEach(({ s, data }, i) => {
  const e = 6 + i * 16;
  header[e] = s >= 256 ? 0 : s;
  header[e + 1] = s >= 256 ? 0 : s;
  header.writeUInt16LE(1, e + 4);
  header.writeUInt16LE(32, e + 6);
  header.writeUInt32LE(data.length, e + 8);
  header.writeUInt32LE(offset, e + 12);
  offset += data.length;
});
mkdirSync("assets", { recursive: true });
writeFileSync(
  "assets/icon.ico",
  Buffer.concat([header, ...images.map((i) => i.data)]),
);

function crc32(buf) {
  let crc = 0xffffffff;
  for (const b of buf) {
    crc ^= b;
    for (let k = 0; k < 8; k++) crc = crc & 1 ? 0xedb88320 ^ (crc >>> 1) : crc >>> 1;
  }
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const t = Buffer.from(type, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([t, data])));
  return Buffer.concat([len, t, data, crc]);
}
function png(size) {
  const rgba = render(size);
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    rgba.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
writeFileSync("assets/icon-preview.png", png(256));

const icnsTypes = [
  ["icp4", 16],
  ["icp5", 32],
  ["icp6", 64],
  ["ic07", 128],
  ["ic08", 256],
  ["ic09", 512],
  ["ic10", 1024],
  ["ic11", 32],
  ["ic12", 64],
  ["ic13", 256],
  ["ic14", 512],
];
const icnsChunks = icnsTypes.map(([type, size]) => {
  const data = png(size);
  const head = Buffer.alloc(8);
  head.write(type, 0, "ascii");
  head.writeUInt32BE(data.length + 8, 4);
  return Buffer.concat([head, data]);
});
const icnsBody = Buffer.concat(icnsChunks);
const icnsHeader = Buffer.alloc(8);
icnsHeader.write("icns", 0, "ascii");
icnsHeader.writeUInt32BE(icnsBody.length + 8, 4);
mkdirSync("packaging/macos", { recursive: true });
writeFileSync("packaging/macos/AppIcon.icns", Buffer.concat([icnsHeader, icnsBody]));

console.log("icon.ico + preview + AppIcon.icns written");
