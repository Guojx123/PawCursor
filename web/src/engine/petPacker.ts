import { deflateSync, inflateSync, strToU8, unzipSync, zipSync } from 'fflate';
import type { MarketplacePet } from '../types/pet';

/** Converts a base64 or data URL into raw bytes. */
export function dataUrlToBytes(dataUrl: string): Uint8Array {
  const idx = dataUrl.indexOf(',');
  const b64 = idx >= 0 ? dataUrl.slice(idx + 1) : dataUrl;
  const binary = atob(b64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

export function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

/**
 * Builds a ready-to-install PawCursor pet folder inside a `.zip` archive:
 *   `<slug>/pet.toml`
 * Drop the unzipped folder into macOS/Windows/Linux pets folder!
 */
export async function buildPetZip(pet: MarketplacePet): Promise<Blob> {
  const folder = sanitizeSlug(pet.slug || pet.id || 'custom-pet');
  const entries: Record<string, Uint8Array> = {};

  if (pet.tomlText) {
    entries[`${folder}/pet.toml`] = strToU8(pet.tomlText);
  } else {
    throw new Error('Missing pet.toml payload');
  }

  const readme = [
    `# ${pet.name} (${folder})`,
    '',
    'Install into PawCursor:',
    '- macOS: ~/Library/Application Support/Cat Cursor/pets/',
    '- Windows: %APPDATA%\\Cat Cursor\\pets\\',
    '',
    `Copy the "${folder}" folder into the pets directory above. PawCursor detects it automatically within 1 second.`,
  ].join('\n');
  entries[`${folder}/README-INSTALL.txt`] = strToU8(readme);

  const zipped = zipSync(entries, { level: 6 });
  return new Blob([zipped as unknown as BlobPart], { type: 'application/zip' });
}

export function triggerBlobDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export interface UnpackedUpload {
  idHint: string;
  tomlText: string;
}

/** Reads dropped files (.toml or a .zip archive containing pet.toml) into a pet pack. */
export async function unpackDroppedFiles(files: FileList | File[]): Promise<UnpackedUpload> {
  const list = Array.from(files);
  if (list.length === 0) throw new Error('No files selected');

  // Case 1: single .zip archive
  const zipFile = list.find((f) => f.name.toLowerCase().endsWith('.zip'));
  if (zipFile) {
    const raw = new Uint8Array(await zipFile.arrayBuffer());
    const entries = unzipSync(raw);
    const paths = Object.keys(entries).filter((p) => !p.includes('__MACOSX') && !p.endsWith('/'));
    const tomlPath = paths.find((p) => p.toLowerCase().endsWith('pet.toml'));
    if (tomlPath) {
      const folder = folderFromZipPath(tomlPath, zipFile.name);
      return {
        idHint: folder,
        tomlText: new TextDecoder().decode(entries[tomlPath]),
      };
    }
    throw new Error('Zip archive does not contain pet.toml');
  }

  // Case 2: direct pet.toml file
  const tomlFile = list.find((f) => f.name.toLowerCase().endsWith('.toml'));
  if (tomlFile) {
    const rel = (tomlFile as File & { webkitRelativePath?: string }).webkitRelativePath || '';
    const idHint = rel ? sanitizeSlug(rel.split('/')[0]) : sanitizeSlug(tomlFile.name.replace(/\.toml$/i, ''));
    return {
      idHint: idHint === 'pet' ? 'my-pet' : idHint,
      tomlText: await tomlFile.text(),
    };
  }

  throw new Error('Please upload pet.toml or a .zip archive containing pet.toml.');
}

function folderFromZipPath(entryPath: string, zipName: string): string {
  const parts = entryPath.split('/').filter(Boolean);
  if (parts.length >= 2) return sanitizeSlug(parts[parts.length - 2]);
  return sanitizeSlug(zipName.replace(/\.zip$/i, ''));
}

export function sanitizeSlug(raw: string): string {
  const cleaned = raw
    .toLowerCase()
    .trim()
    .replace(/[^a-z0-9-_]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 36);
  if (!cleaned || cleaned === 'black' || cleaned === 'orange') {
    return cleaned ? `${cleaned}-custom` : 'custom-pet';
  }
  return cleaned;
}

/** Encodes a pet.toml into a URL-safe deflate-compressed token so users can share rig pets via a link. */
export function encodeTomlShareLink(id: string, tomlText: string): string {
  const payload = JSON.stringify({ id, toml: tomlText });
  const compressed = deflateSync(strToU8(payload), { level: 9 });
  const b64 = bytesToBase64(compressed).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  const url = new URL(window.location.href);
  url.search = '';
  url.hash = `share=${b64}`;
  return url.toString();
}

export function decodeTomlShareHash(hash: string): { id: string; toml: string } | null {
  const match = hash.match(/share=([A-Za-z0-9_-]+)/);
  if (!match) return null;
  try {
    const b64 = match[1].replace(/-/g, '+').replace(/_/g, '/');
    const pad = b64.length % 4 ? '='.repeat(4 - (b64.length % 4)) : '';
    const bytes = dataUrlToBytes(b64 + pad);
    const json = new TextDecoder().decode(inflateSync(bytes));
    const parsed = JSON.parse(json) as { id?: string; toml?: string };
    if (typeof parsed.toml === 'string' && parsed.toml.length > 0) {
      return { id: sanitizeSlug(parsed.id || 'shared-pet'), toml: parsed.toml };
    }
    return null;
  } catch {
    return null;
  }
}
