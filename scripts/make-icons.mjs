// Every size of the app's icon, made from two pictures in backend/icons:
//   app-icon.png        the whole icon, from 48 px up
//   app-icon-small.png  only the figure, on nothing: under 48 px the letters cannot be read
// Run `node scripts/make-icons.mjs` after changing one of them. The phones' own
// pictures are not made here: backend/mobile/ios-icon and android-icon.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { crc32, deflateSync, inflateSync } from "node:zlib";

const root = resolve(import.meta.dirname, "..");
const FULL_FROM = 48;

/** The Paeth predictor of the PNG filters. */
function paeth(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

/** Undoes (`sign` 1) or applies (-1) PNG filter `type` on one line. */
function filterLine(type, line, above, sign) {
  const out = Buffer.alloc(line.length);
  const known = sign === 1 ? out : line;
  for (let i = 0; i < line.length; i++) {
    const a = i >= 4 ? known[i - 4] : 0, b = above[i], c = i >= 4 ? above[i - 4] : 0;
    const guess = [0, a, b, (a + b) >> 1, paeth(a, b, c)][type];
    out[i] = line[i] + sign * guess;
  }
  return out;
}

function decodePng(file) {
  const png = readFileSync(file);
  const data = [];
  let size = 0;
  for (let at = 8; at < png.length; ) {
    const length = png.readUInt32BE(at);
    const body = png.subarray(at + 8, at + 8 + length);
    const type = png.toString("latin1", at + 4, at + 8);
    if (type === "IHDR") {
      size = body.readUInt32BE(0);
      if (size !== body.readUInt32BE(4) || body[8] !== 8 || body[9] !== 6 || body[12] !== 0) {
        throw new Error(`${file} must be a square 8-bit RGBA picture, not interlaced`);
      }
    } else if (type === "IDAT") data.push(body);
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(data));
  const stride = size * 4;
  const lines = [];
  for (let y = 0; y < size; y++) {
    const at = y * (stride + 1);
    lines.push(filterLine(raw[at], raw.subarray(at + 1, at + 1 + stride), lines[y - 1] ?? Buffer.alloc(stride), 1));
  }
  return { size, rgba: Buffer.concat(lines) };
}

function encodePng({ size, rgba }) {
  const stride = size * 4;
  const lines = [];
  for (let y = 0; y < size; y++) {
    const line = rgba.subarray(y * stride, (y + 1) * stride);
    const above = y ? rgba.subarray((y - 1) * stride, y * stride) : Buffer.alloc(stride);
    // The filter whose result stays closest to zero packs best.
    const tries = [0, 1, 2, 3, 4].map((type) => {
      const bytes = filterLine(type, line, above, -1);
      return { type, bytes, cost: bytes.reduce((sum, v) => sum + (v < 128 ? v : 256 - v), 0) };
    });
    const best = tries.reduce((a, b) => (b.cost < a.cost ? b : a));
    lines.push(Buffer.from([best.type]), best.bytes);
  }
  const chunk = (type, body) => {
    const out = Buffer.alloc(12 + body.length);
    out.writeUInt32BE(body.length, 0);
    out.write(type, 4, "latin1");
    body.copy(out, 8);
    out.writeUInt32BE(crc32(out.subarray(4, 8 + body.length)), 8 + body.length);
    return out;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header.set([8, 6], 8);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", header),
    chunk("sRGB", Buffer.from([0])),
    chunk("IDAT", deflateSync(Buffer.concat(lines), { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const toLight = Float64Array.from({ length: 256 }, (_, i) =>
  i <= 10.31475 ? i / 255 / 12.92 : ((i / 255 + 0.055) / 1.055) ** 2.4);
const toByte = (light) =>
  Math.round(255 * (light <= 0.0031308 ? light * 12.92 : 1.055 * Math.min(1, light) ** (1 / 2.4) - 0.055));

/** Which source pixels make each new one, and how much (Lanczos, three lobes). */
function weights(from, to) {
  const scale = from / to;
  const lobe = (x) => {
    if (x === 0) return 1;
    if (Math.abs(x) >= 3) return 0;
    const p = Math.PI * x;
    return (3 * Math.sin(p) * Math.sin(p / 3)) / (p * p);
  };
  return Array.from({ length: to }, (_, i) => {
    const centre = (i + 0.5) * scale;
    const parts = [];
    for (let j = Math.ceil(centre - 3 * scale - 0.5); j <= centre + 3 * scale - 0.5; j++) {
      parts.push([j, lobe((j + 0.5 - centre) / scale)]);
    }
    const sum = parts.reduce((total, [, w]) => total + w, 0);
    // Past the picture's edge there is nothing, not a copy of the edge.
    return parts.filter(([j]) => j >= 0 && j < from).map(([j, w]) => [j, w / sum]);
  });
}

/** Smaller, in linear light and with the colour weighed by its opacity: no dark or light fringe. */
function shrink({ size: from, rgba }, size) {
  const along = weights(from, size);
  const half = new Float64Array(size * from * 4);
  for (let y = 0; y < from; y++) {
    for (let x = 0; x < size; x++) {
      const to = (y * size + x) * 4;
      for (const [j, weight] of along[x]) {
        const at = (y * from + j) * 4;
        const alpha = (rgba[at + 3] / 255) * weight;
        for (let c = 0; c < 3; c++) half[to + c] += toLight[rgba[at + c]] * alpha;
        half[to + 3] += alpha;
      }
    }
  }
  const out = Buffer.alloc(size * size * 4);
  const sum = new Float64Array(4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      sum.fill(0);
      for (const [j, weight] of along[y]) {
        for (let c = 0; c < 4; c++) sum[c] += half[(j * size + x) * 4 + c] * weight;
      }
      const alpha = Math.min(1, sum[3]);
      if (alpha < 1 / 512) continue;
      const at = (y * size + x) * 4;
      for (let c = 0; c < 3; c++) out[at + c] = toByte(Math.max(0, sum[c] / alpha));
      out[at + 3] = Math.round(alpha * 255);
    }
  }
  return { size, rgba: out };
}

/** A picture inside an .ico the old way: BGRA from the bottom line up, then a mask. */
function icoBitmap({ size, rgba }) {
  const maskLine = Math.ceil(size / 32) * 4;
  const out = Buffer.alloc(40 + size * size * 4 + maskLine * size);
  out.writeUInt32LE(40, 0);
  out.writeInt32LE(size, 4);
  out.writeInt32LE(size * 2, 8);
  out.writeUInt16LE(1, 12);
  out.writeUInt16LE(32, 14);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const from = ((size - 1 - y) * size + x) * 4, to = 40 + (y * size + x) * 4;
      out[to] = rgba[from + 2];
      out[to + 1] = rgba[from + 1];
      out[to + 2] = rgba[from];
      out[to + 3] = rgba[from + 3];
      if (rgba[from + 3] === 0) out[40 + size * size * 4 + y * maskLine + (x >> 3)] |= 0x80 >> (x & 7);
    }
  }
  return out;
}

function ico(pictures) {
  const head = Buffer.alloc(6 + 16 * pictures.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pictures.length, 4);
  const bodies = pictures.map((picture) => (picture.size > 48 ? encodePng(picture) : icoBitmap(picture)));
  let offset = head.length;
  pictures.forEach(({ size }, i) => {
    const at = 6 + 16 * i;
    head.writeUInt8(size % 256, at); // 0 stands for 256
    head.writeUInt8(size % 256, at + 1);
    head.writeUInt16LE(1, at + 4);
    head.writeUInt16LE(32, at + 6);
    head.writeUInt32LE(bodies[i].length, at + 8);
    head.writeUInt32LE(offset, at + 12);
    offset += bodies[i].length;
  });
  return Buffer.concat([head, ...bodies]);
}

const full = decodePng(resolve(root, "backend/icons/app-icon.png"));
const small = decodePng(resolve(root, "backend/icons/app-icon-small.png"));
const at = (size) => shrink(size < FULL_FROM ? small : full, size);
function write(path, bytes) {
  const file = resolve(root, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, bytes);
  console.log(`${path}  ${bytes.length} bytes`);
}

// Tauri takes the first picture for the window's own icon: 32 px. The rest are the sizes Windows asks for from 100% to 250%.
write("backend/icons/icon.ico", ico([32, 16, 20, 24, 30, 36, 40, 48, 60, 64, 72, 80, 96, 256].map(at)));
write("backend/icons/32x32.png", encodePng(at(32)));
write("backend/icons/128x128.png", encodePng(at(128)));
write("backend/icons/128x128@2x.png", encodePng(at(256))); // docs/sidestore.json links to this name
write("backend/icons/icon.png", encodePng(at(512)));
for (const size of [16, 20, 24, 32, 40]) write(`backend/icons/tray/${size}.png`, encodePng(at(size)));
for (const size of [16, 32, 48, 128]) write(`extension/icons/${size}.png`, encodePng(at(size)));
write("extension/icons/mark.png", encodePng(shrink(small, 96)));
// Drawn at up to 40 and 118 px in the app, so these hold on a screen at 250%.
write("frontend/lib/assets/logo-small.png", encodePng(shrink(small, 96)));
write("frontend/lib/assets/logo.png", encodePng(shrink(full, 320)));
// Settings shows the figure at 132 px.
write("frontend/lib/assets/figure.png", encodePng(shrink(small, 320)));
write("site/assets/app-icon-small.png", encodePng(shrink(small, 96)));
write("site/assets/app-icon.png", encodePng(shrink(full, 256)));
// The readme's banner carries the icon in itself: GitHub shows no other file from inside an SVG.
const banner = resolve(root, "docs/assets/hero.svg");
const picture = `data:image/png;base64,${encodePng(at(256)).toString("base64")}`;
writeFileSync(banner, readFileSync(banner, "utf8").replace(/(<image id="app-icon"[^>]*href=")[^"]*/, `$1${picture}`));
