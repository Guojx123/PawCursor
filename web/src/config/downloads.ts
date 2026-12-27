export type DownloadChannel = 'mirror' | 'direct';

export const REPO_URL = 'https://github.com/Mars-Sea/PawCursor';
export const RELEASES_URL = `${REPO_URL}/releases/latest`;
const DOWNLOAD_URL = `${RELEASES_URL}/download`;

export const MAC_ARM64_URL = `${DOWNLOAD_URL}/PawCursor-macos-arm64.dmg`;
export const MAC_X64_URL = `${DOWNLOAD_URL}/PawCursor-macos-x86_64.dmg`;
export const WIN_X64_URL = `${DOWNLOAD_URL}/PawCursor-windows-x86_64.exe`;
export const WIN_ARM64_URL = `${DOWNLOAD_URL}/PawCursor-windows-arm64.exe`;
export const LINUX_X64_APPIMAGE_URL = `${DOWNLOAD_URL}/PawCursor-linux-x86_64.AppImage`;
export const LINUX_X64_DEB_URL = `${DOWNLOAD_URL}/PawCursor-linux-x86_64.deb`;
export const LINUX_ARM64_APPIMAGE_URL = `${DOWNLOAD_URL}/PawCursor-linux-arm64.AppImage`;
export const LINUX_ARM64_DEB_URL = `${DOWNLOAD_URL}/PawCursor-linux-arm64.deb`;

const DEFAULT_PRIMARY_PROXY = 'https://gh-proxy.com/';

function normalizeProxyPrefix(raw: string | undefined): string | null {
  const trimmed = (raw ?? '').trim();
  if (!trimmed) return null;
  if (!/^https?:\/\//i.test(trimmed)) return null;
  return trimmed.endsWith('/') ? trimmed : `${trimmed}/`;
}

interface MirrorNode {
  prefix: string;
  host: string;
}

function toMirrorNode(prefix: string): MirrorNode {
  let host = prefix.replace(/^https?:\/\//i, '').replace(/\/+$/, '');
  try {
    host = new URL(prefix).host;
  } catch {
    // Keep sanitized fallback string
  }
  return { prefix, host };
}

function buildMirrorNodes(): MirrorNode[] {
  const envPrimary = normalizeProxyPrefix(import.meta.env.VITE_DOWNLOAD_PROXY_PREFIX);
  const envFallback = normalizeProxyPrefix(import.meta.env.VITE_DOWNLOAD_PROXY_FALLBACK_PREFIX);

  const primary = envPrimary ?? DEFAULT_PRIMARY_PROXY;
  const prefixes = [primary];
  if (envFallback && envFallback !== primary) {
    prefixes.push(envFallback);
  }

  return prefixes.map(toMirrorNode);
}

export const MIRROR_NODES: readonly MirrorNode[] = buildMirrorNodes();

export function resolveDownloadUrl(
  directUrl: string,
  channel: DownloadChannel,
  mirrorIndex = 0,
): string {
  if (channel === 'direct' || directUrl === RELEASES_URL) {
    return directUrl;
  }
  const node = MIRROR_NODES[mirrorIndex] ?? MIRROR_NODES[0];
  if (!node) return directUrl;
  return `${node.prefix}${directUrl}`;
}
