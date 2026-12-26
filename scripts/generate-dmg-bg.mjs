import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, '..');
const dmgDir = path.join(root, 'assets', 'dmg');
const svgPath = path.join(dmgDir, 'dmg-background.svg');
const outTiff = path.join(dmgDir, 'background.tiff');
const outPreview = path.join(dmgDir, 'background@2x.png');

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pawcursor-dmg-bg-'));

const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  CRC_TABLE[n] = c >>> 0;
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crcBuf]);
}

/** Crops a non-interlaced PNG to its top `cropHeight` scanlines without touching pixel data. */
function cropPngTop(srcPath, cropHeight, dstPath) {
  const buf = fs.readFileSync(srcPath);
  const sig = buf.subarray(0, 8);
  let pos = 8;
  let ihdr = null;
  const idats = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.subarray(pos + 4, pos + 8).toString('ascii');
    const data = buf.subarray(pos + 8, pos + 8 + len);
    pos += 12 + len;
    if (type === 'IHDR') ihdr = Buffer.from(data);
    else if (type === 'IDAT') idats.push(data);
  }
  const width = ihdr.readUInt32BE(0);
  const bitDepth = ihdr[8];
  const colorType = ihdr[9];
  const channels = colorType === 6 ? 4 : colorType === 2 ? 3 : colorType === 4 ? 2 : 1;
  const stride = 1 + Math.ceil((width * channels * bitDepth) / 8);
  const raw = zlib.inflateSync(Buffer.concat(idats));
  const croppedRaw = raw.subarray(0, stride * cropHeight);
  ihdr.writeUInt32BE(cropHeight, 4);
  const out = Buffer.concat([
    sig,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(croppedRaw, { level: 9 })),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
  fs.writeFileSync(dstPath, out);
}

function rasterize(maxDim, width, height, dpi, outPng) {
  execFileSync('qlmanage', ['-t', '-s', String(maxDim), '-o', tmp, svgPath], { stdio: 'pipe' });
  const produced = path.join(tmp, `${path.basename(svgPath)}.png`);
  const cropped = path.join(tmp, `cropped-${width}x${height}.png`);
  cropPngTop(produced, height, cropped);
  execFileSync('sips', ['-s', 'dpiHeight', String(dpi), '-s', 'dpiWidth', String(dpi), cropped, '--out', outPng], {
    stdio: 'pipe',
  });
}

try {
  const png1x = path.join(tmp, 'background-1x.png');
  const png2x = path.join(tmp, 'background-2x.png');

  // Render at exact 2x (1320x840) and 1x (660x420), then pack into a macOS HiDPI multi-rep TIFF
  // so Finder displays exact 660x420 pt geometry with crisp Retina pixels.
  rasterize(1320, 1320, 840, 144, png2x);
  execFileSync('sips', ['-z', '420', '660', '-s', 'dpiHeight', '72', '-s', 'dpiWidth', '72', png2x, '--out', png1x], {
    stdio: 'pipe',
  });

  execFileSync('tiffutil', ['-cathidpicheck', png1x, png2x, '-out', outTiff], { stdio: 'pipe' });
  fs.copyFileSync(png2x, outPreview);

  console.log(
    `Generated:\n  ${outTiff} (${fs.statSync(outTiff).size} bytes)\n  ${outPreview} (${fs.statSync(outPreview).size} bytes)`,
  );
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
