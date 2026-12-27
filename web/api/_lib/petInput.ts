export const MAX_TOML_BYTES = 256 * 1024;
export const MAX_PREVIEW_BYTES = 512 * 1024;
export const ALLOWED_NESTS = new Set(['cushion', 'box', 'basket', 'grass', 'cloud', 'pad']);
export const ALLOWED_GAITS = new Set(['step', 'hop', 'float', 'glide']);

export function decodeBase64Data(raw: string): Buffer {
  const idx = raw.indexOf(',');
  return Buffer.from(idx >= 0 ? raw.slice(idx + 1) : raw, 'base64');
}

export function isPngOrWebp(buf: Buffer): 'image/png' | 'image/webp' | null {
  if (buf.length < 12) return null;
  if (buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47) return 'image/png';
  if (buf.subarray(0, 4).toString('ascii') === 'RIFF' && buf.subarray(8, 12).toString('ascii') === 'WEBP') {
    return 'image/webp';
  }
  return null;
}

// Lightweight upload checks only. The engine owns TOML parsing and schema validation.
export function tomlUploadError(text: string): string | null {
  if (!text || Buffer.byteLength(text, 'utf8') > MAX_TOML_BYTES) {
    return 'pet.toml is missing or exceeds 256 KB.';
  }
  if (!text.includes('format') || !/\[[ \t]*colors[ \t]*\]/.test(text)) {
    return 'pet.toml must include a format version and [colors].';
  }
  return null;
}
