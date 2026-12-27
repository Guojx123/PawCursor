import type { VercelRequest, VercelResponse } from '@vercel/node';
import { incrementPetStat } from '../../_lib/petStats.js';

export default function handler(req: VercelRequest, res: VercelResponse) {
  return incrementPetStat(req, res, 'downloads');
}
