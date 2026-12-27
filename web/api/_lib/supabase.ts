import { createClient, type SupabaseClient } from '@supabase/supabase-js';
import { toOfficialStatsRowId } from './officialPets.js';

let cached: SupabaseClient | null | undefined;

export function isCloudConfigured(): boolean {
  const url = process.env.SUPABASE_URL || process.env.NEXT_PUBLIC_SUPABASE_URL;
  const key = process.env.SUPABASE_SERVICE_ROLE_KEY || process.env.SUPABASE_ANON_KEY;
  return Boolean(url && key);
}

export function getSupabase(): SupabaseClient | null {
  if (cached !== undefined) return cached;
  const url = process.env.SUPABASE_URL || process.env.NEXT_PUBLIC_SUPABASE_URL;
  const key = process.env.SUPABASE_SERVICE_ROLE_KEY || process.env.SUPABASE_ANON_KEY;
  if (!url || !key) {
    cached = null;
    return null;
  }
  cached = createClient(url, key, {
    auth: { persistSession: false, autoRefreshToken: false },
  });
  return cached;
}

export interface DbPetRow {
  id: string;
  slug: string;
  name: string;
  author: string;
  description: string;
  kind: 'rig' | 'sheet';
  voice: string;
  nest_style: string;
  gait: string;
  actions_count: number;
  toml_text: string | null;
  sheet_json: string | null;
  sheet_filename: string | null;
  sheet_url: string | null;
  preview_url: string | null;
  downloads: number;
  likes: number;
  created_at: string;
}

export async function ensureOfficialStatsRow(supabase: SupabaseClient, petId: string): Promise<string> {
  const rowId = toOfficialStatsRowId(petId);
  const { error } = await supabase.from('marketplace_pets').upsert(
    {
      id: rowId,
      slug: petId,
      name: petId,
      author: '__official_stats__',
      description: '',
      kind: 'rig',
      voice: 'MEOW!',
      nest_style: 'cushion',
      gait: 'step',
      actions_count: 0,
      downloads: 0,
      likes: 0,
    },
    { onConflict: 'id', ignoreDuplicates: true },
  );
  if (error) {
    throw new Error(error.message);
  }
  return rowId;
}

export function rowToApiPet(row: DbPetRow) {
  return {
    id: row.id,
    slug: row.slug,
    name: row.name,
    author: row.author,
    description: row.description,
    kind: row.kind,
    voice: row.voice,
    nestStyle: row.nest_style,
    gait: row.gait,
    actionsCount: row.actions_count,
    tomlText: row.toml_text ?? undefined,
    sheetJson: row.sheet_json ?? undefined,
    sheetFilename: row.sheet_filename ?? undefined,
    sheetUrl: row.sheet_url ?? undefined,
    previewUrl: row.preview_url ?? undefined,
    downloads: row.downloads,
    likes: row.likes,
    createdAt: row.created_at,
    official: false,
  };
}
