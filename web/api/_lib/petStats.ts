import type { VercelRequest, VercelResponse } from '@vercel/node';
import { isOfficialPetId, isOfficialStatsRowId } from './officialPets.js';
import { ensureOfficialStatsRow, getSupabase } from './supabase.js';

export async function incrementPetStat(
  req: VercelRequest,
  res: VercelResponse,
  stat: 'likes' | 'downloads',
) {
  res.setHeader('Cache-Control', 'no-store');
  if (req.method !== 'POST') {
    return res.status(405).json({ error: 'Method not allowed' });
  }
  const id = typeof req.query.id === 'string' ? req.query.id.trim() : '';
  if (!id || isOfficialStatsRowId(id)) {
    return res.status(400).json({ error: 'Invalid pet id' });
  }
  const delta = (req.body as { delta?: number } | undefined)?.delta === -1 ? -1 : 1;
  const supabase = getSupabase();
  if (!supabase) {
    return res.status(200).json({ cloud: false, [stat]: null });
  }
  let targetId = id;
  if (isOfficialPetId(id)) {
    try {
      targetId = await ensureOfficialStatsRow(supabase, id);
    } catch (err) {
      return res.status(500).json({ error: err instanceof Error ? err.message : 'Failed to initialize stats' });
    }
  }
  const { data, error } = stat === 'likes'
    ? await supabase.rpc('increment_pet_likes', { pet_id: targetId, delta })
    : await supabase.rpc('increment_pet_downloads', { pet_id: targetId });
  if (error) {
    return res.status(500).json({ error: error.message });
  }
  return res.status(200).json({ cloud: true, [stat]: Number(data ?? 0) });
}
