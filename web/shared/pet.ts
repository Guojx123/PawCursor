/** A shared archive folder and marketplace slug. Built-in names are reserved. */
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
