import { mkdirSync, writeFileSync } from "node:fs";
import { deflateSync } from "node:zlib";
import { join } from "node:path";

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const typeBuf = Buffer.from(type, "ascii");
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crcBuf]);
}

function encodePng(width, height, rgba) {
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const idat = deflateSync(raw, { level: 9 });
  return Buffer.concat([
    signature,
    chunk("IHDR", ihdr),
    chunk("IDAT", idat),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function inRoundedRect(x, y, rx, ry, rw, rh, rad) {
  const cx = Math.max(rx + rad, Math.min(x, rx + rw - rad));
  const cy = Math.max(ry + rad, Math.min(y, ry + rh - rad));
  const dx = x - cx;
  const dy = y - cy;
  return dx * dx + dy * dy <= rad * rad;
}

function samplePixel(nx, ny) {
  // Outer rounded badge
  if (!inRoundedRect(nx, ny, 0.05, 0.05, 0.9, 0.9, 0.22)) {
    return [0, 0, 0, 0];
  }

  // Background gradient (deep indigo -> vivid royal indigo)
  const t = Math.max(0, Math.min(1, (ny - 0.05) / 0.9));
  let r = Math.round(79 * (1 - t) + 30 * t);
  let g = Math.round(70 * (1 - t) + 27 * t);
  let b = Math.round(229 * (1 - t) + 75 * t);

  // Subtle inner keycap rim
  const inOuterKey = inRoundedRect(nx, ny, 0.14, 0.14, 0.72, 0.72, 0.14);
  const inInnerKey = inRoundedRect(nx, ny, 0.18, 0.18, 0.64, 0.64, 0.11);
  if (inOuterKey && !inInnerKey) {
    r = Math.round(r * 0.55 + 165 * 0.45);
    g = Math.round(g * 0.55 + 180 * 0.45);
    b = Math.round(b * 0.55 + 252 * 0.45);
  }

  // Crisp geometric "T" (keycap typography)
  const inTopBar = inRoundedRect(nx, ny, 0.27, 0.28, 0.46, 0.125, 0.035);
  const inStem = inRoundedRect(nx, ny, 0.435, 0.34, 0.13, 0.40, 0.035);
  if (inTopBar || inStem) {
    return [248, 250, 252, 255];
  }

  return [r, g, b, 255];
}

function renderIcon(size) {
  const rgba = Buffer.alloc(size * size * 4);
  const ss = 4;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < ss; sy++) {
        for (let sx = 0; sx < ss; sx++) {
          const nx = (x + (sx + 0.5) / ss) / size;
          const ny = (y + (sy + 0.5) / ss) / size;
          const [pr, pg, pb, pa] = samplePixel(nx, ny);
          r += pr * (pa / 255);
          g += pg * (pa / 255);
          b += pb * (pa / 255);
          a += pa;
        }
      }
      const n = ss * ss;
      const alpha = a / n;
      const idx = (y * size + x) * 4;
      if (alpha > 0.001) {
        rgba[idx] = Math.min(255, Math.round((r / n) / (alpha / 255)));
        rgba[idx + 1] = Math.min(255, Math.round((g / n) / (alpha / 255)));
        rgba[idx + 2] = Math.min(255, Math.round((b / n) / (alpha / 255)));
        rgba[idx + 3] = Math.min(255, Math.round(alpha));
      }
    }
  }
  return encodePng(size, size, rgba);
}

function encodeIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2); // icon
  header.writeUInt16LE(entries.length, 4);

  const dir = Buffer.alloc(entries.length * 16);
  let offset = 6 + dir.length;
  for (let i = 0; i < entries.length; i++) {
    const { size, png } = entries[i];
    const base = i * 16;
    dir[base] = size >= 256 ? 0 : size;
    dir[base + 1] = size >= 256 ? 0 : size;
    dir[base + 2] = 0;
    dir[base + 3] = 0;
    dir.writeUInt16LE(1, base + 4);
    dir.writeUInt16LE(32, base + 6);
    dir.writeUInt32LE(png.length, base + 8);
    dir.writeUInt32LE(offset, base + 12);
    offset += png.length;
  }
  return Buffer.concat([header, dir, ...entries.map((e) => e.png)]);
}

function encodeIcns(entries) {
  const blocks = entries.map(({ type, png }) => {
    const header = Buffer.alloc(8);
    header.write(type, 0, 4, "ascii");
    header.writeUInt32BE(8 + png.length, 4);
    return Buffer.concat([header, png]);
  });
  const totalLen = 8 + blocks.reduce((sum, b) => sum + b.length, 0);
  const fileHeader = Buffer.alloc(8);
  fileHeader.write("icns", 0, 4, "ascii");
  fileHeader.writeUInt32BE(totalLen, 4);
  return Buffer.concat([fileHeader, ...blocks]);
}

const tauriIconsDir = join(process.cwd(), "src-tauri", "icons");
const extIconsDir = join(process.cwd(), "extensions", "src", "icons");
mkdirSync(tauriIconsDir, { recursive: true });
mkdirSync(extIconsDir, { recursive: true });

const png16 = renderIcon(16);
const png32 = renderIcon(32);
const png48 = renderIcon(48);
const png64 = renderIcon(64);
const png128 = renderIcon(128);
const png256 = renderIcon(256);
const png512 = renderIcon(512);
const png1024 = renderIcon(1024);

writeFileSync(join(tauriIconsDir, "32x32.png"), png32);
writeFileSync(join(tauriIconsDir, "128x128.png"), png128);
writeFileSync(join(tauriIconsDir, "128x128@2x.png"), png256);
writeFileSync(join(tauriIconsDir, "icon.png"), png512);
writeFileSync(
  join(tauriIconsDir, "icon.ico"),
  encodeIco([
    { size: 16, png: png16 },
    { size: 32, png: png32 },
    { size: 48, png: png48 },
    { size: 256, png: png256 },
  ])
);
writeFileSync(
  join(tauriIconsDir, "icon.icns"),
  encodeIcns([
    { type: "icp4", png: png16 },
    { type: "icp5", png: png32 },
    { type: "icp6", png: png64 },
    { type: "ic07", png: png128 },
    { type: "ic08", png: png256 },
    { type: "ic09", png: png512 },
    { type: "ic10", png: png1024 },
    { type: "ic11", png: png32 },
    { type: "ic12", png: png64 },
    { type: "ic13", png: png256 },
    { type: "ic14", png: png512 },
  ])
);

writeFileSync(join(extIconsDir, "icon-16.png"), png16);
writeFileSync(join(extIconsDir, "icon-48.png"), png48);
writeFileSync(join(extIconsDir, "icon-128.png"), png128);

console.log("Generated Type Toll icons successfully.");
