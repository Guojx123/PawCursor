import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const webDir = path.resolve(__dirname, '..');
const repoDir = path.resolve(webDir, '..');

// 1. Sync audio cues from assets/audio -> web/public/audio
const audioSrc = path.join(repoDir, 'assets', 'audio');
const audioDst = path.join(webDir, 'public', 'audio');
fs.mkdirSync(audioDst, { recursive: true });
for (const file of fs.readdirSync(audioSrc)) {
  if (file.endsWith('.wav')) {
    fs.copyFileSync(path.join(audioSrc, file), path.join(audioDst, file));
  }
}

// 2. The download and copy button share one public file.
const skillPath = path.join(repoDir, 'skills', 'cat-cursor-pet', 'SKILL.md');
const skillText = fs.readFileSync(skillPath, 'utf8');
fs.mkdirSync(path.join(webDir, 'src', 'data'), { recursive: true });
fs.writeFileSync(path.join(webDir, 'public', 'cat-cursor-pet-SKILL.md'), skillText, 'utf8');

// 3. Extract the example fox TOML from SKILL.md section 7 so visitors can try it too!
const foxMatch = skillText.match(/```toml\n(format = 1\nname = "小狐狸"[\s\S]*?)```/);
if (!foxMatch) throw new Error('Missing meadow-fox example in SKILL.md');

// 4. Sync built-in & example pets -> web/src/data/seedPets.ts
const seedDefs = [
  {
    id: 'orange',
    file: path.join(repoDir, 'pets', 'orange', 'pet.toml'),
    builtin: true,
    createdAt: '2026-12-01T10:00:00Z',
    descriptionZh: '虎斑金渐层猫，杏金色被毛配金棕虎斑纹、绿色大眼和奶油色肚皮爪子，配有温暖纸箱窝。',
    descriptionEn: 'Golden shaded tabby with apricot-gold coat, golden-brown stripes, green eyes and a cozy cardboard box nest.',
  },
  {
    id: 'black',
    file: path.join(repoDir, 'pets', 'black', 'pet.toml'),
    builtin: true,
    createdAt: '2026-12-01T09:00:00Z',
    descriptionZh: '丝绒黑猫与金色空心圆眼，夜空深蓝毛绒圆窝点缀星星徽章。',
    descriptionEn: 'Velvet black cat with hollow golden eyes and a midnight star cushion nest.',
  },
  {
    id: 'shiba',
    file: path.join(repoDir, 'examples', 'pets', 'shiba', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-10T10:00:00Z',
    descriptionZh: '元气卷尾柴犬，会坐立作揖、转圈欢呼、汪汪冒泡，配藤编骨头窝。',
    descriptionEn: 'Cheerful shiba with a curly tail who begs, spins, barks, and naps in a woven basket.',
  },
  {
    id: 'rabbit',
    file: path.join(repoDir, 'examples', 'pets', 'rabbit', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-11T10:00:00Z',
    descriptionZh: '双脚蹦跳步态的小白兔，长耳朵灵动摇摆，开心时会翻跟头，窝在花草垫里。',
    descriptionEn: 'Hopping white rabbit with long ears, joyful flips, and a blooming grass nest.',
  },
  {
    id: 'lihua-classic',
    file: path.join(repoDir, 'examples', 'pets', 'lihua-classic', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-14T10:00:00Z',
    descriptionZh: '中华田园经典棕狸花，橄榄绿猫眼配深背脊条纹，猎手般敏捷的伏击动作。',
    descriptionEn: 'Classic Chinese Li Hua brown tabby with olive-jade eyes and agile hunter moves.',
  },
  {
    id: 'lihua-socks',
    file: path.join(repoDir, 'examples', 'pets', 'lihua-socks', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-15T10:00:00Z',
    descriptionZh: '奶油白手套与开脸花纹的狸花猫，翡翠绿大眼，爱玩闹会主动扑爪。',
    descriptionEn: 'Tabby cat with white socks, cream bib, emerald eyes, and playful paws.',
  },
  {
    id: 'lihua-silver',
    file: path.join(repoDir, 'examples', 'pets', 'lihua-silver', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-16T10:00:00Z',
    descriptionZh: '冷调银灰狸花，炭黑鱼骨纹与琥珀金瞳，身段利落修长。',
    descriptionEn: 'Sleek silver-grey tabby with charcoal mackerel stripes and amber-gold eyes.',
  },
  {
    id: 'penguin',
    file: path.join(repoDir, 'examples', 'pets', 'penguin', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-20T10:00:00Z',
    descriptionZh: '双足直立骨骼的小企鹅，左右摇摆走路、挥鳍拍打光标，右键高举双鳍大喊 NOOT!。',
    descriptionEn: 'Waddling biped penguin with flippers, bright beak, and joyful NOOT! calls.',
  },
  {
    id: 'bluebird',
    file: path.join(repoDir, 'examples', 'pets', 'bluebird', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-21T10:00:00Z',
    descriptionZh: '羽翼骨骼小蓝鸟，慢走时在桌面蹦跳，快速追逐光标时自动展翅飞翔。',
    descriptionEn: 'Plump avian songbird that hops on the desk and spreads its wings to fly when chasing.',
  },
  {
    id: 'slime',
    file: path.join(repoDir, 'examples', 'pets', 'slime', 'pet.toml'),
    builtin: false,
    createdAt: '2026-12-22T10:00:00Z',
    descriptionZh: '零腿软体骨骼的薄荷果冻史莱姆，弹性挤压拉伸弹跳，打盹时融化成一滩小麻薯。',
    descriptionEn: 'Legless blob jelly slime with bouncy squash-and-stretch hops and cozy mochi naps.',
  },
  {
    id: 'meadow-fox',
    tomlText: foxMatch[1].trim().replace('author = "你的名字"', 'author = "PawCursor"') + '\n',
    builtin: false,
    createdAt: '2026-12-18T10:00:00Z',
    descriptionZh: '在草丛边好奇寻踪的小狐狸，右键压低前身嗅探，站立时偶尔抬头嗅风。',
    descriptionEn: 'A curious meadow fox that sniffs on right-click and checks the wind while standing.',
  },
  {
    id: 'british-shorthair',
    file: path.join(repoDir, 'examples', 'pets', 'british-shorthair', 'pet.toml'),
    builtin: true,
    createdAt: '2026-12-29T10:00:00Z',
    descriptionZh: '银灰色英短幼猫，橄榄金色大圆眼、柔和银灰虎斑纹、白口鼻和白爪子，圆脸圆耳爱打滚。',
    descriptionEn: 'Chubby silver-grey British Shorthair kitten with round olive-gold eyes, soft silver tabby stripes and white paws.',
  },
  {
    id: 'brown-teddy',
    file: path.join(repoDir, 'examples', 'pets', 'brown-teddy', 'pet.toml'),
    builtin: true,
    createdAt: '2026-12-29T11:00:00Z',
    descriptionZh: '焦糖棕卷毛立耳泰迪小狗，圆滚滚黑亮大眼、奶油色口鼻和粉色小舌头，会吐舌作揖、追尾巴转圈。',
    descriptionEn: 'Curly-coated caramel-brown upright-eared teddy poodle with dark glossy eyes, pink tongue and a happy wag.',
  },
];

// Read the same metadata as Creator Studio. Only built-ins may use reserved IDs.
const module = await WebAssembly.compile(fs.readFileSync(path.join(webDir, 'src/engine/cat_cursor_wasm.wasm')));
const wasm = new WebAssembly.Instance(module).exports;
const engine = wasm.engine_new();
function metadata(def, text) {
  const id = Buffer.from(def.id);
  const body = Buffer.from(text);
  const idPtr = wasm.wasm_alloc(id.length);
  const ptr = wasm.wasm_alloc(body.length);
  try {
    new Uint8Array(wasm.memory.buffer, idPtr, id.length).set(id);
    new Uint8Array(wasm.memory.buffer, ptr, body.length).set(body);
    const len = wasm.engine_validate_toml(engine, idPtr, id.length, ptr, body.length, def.builtin ? 0 : 1);
    const meta = JSON.parse(Buffer.from(wasm.memory.buffer, wasm.engine_json_ptr(engine), len).toString());
    if (!meta.ok) throw new Error(`${def.id}: ${meta.error}`);
    return meta;
  } finally {
    wasm.wasm_dealloc(ptr, body.length);
    wasm.wasm_dealloc(idPtr, id.length);
  }
}

const seedPets = seedDefs.map((def) => {
  const tomlText = def.tomlText ?? fs.readFileSync(def.file, 'utf8');
  const meta = metadata(def, tomlText);
  return {
    id: def.id,
    slug: def.id,
    name: meta.name,
    author: meta.author && meta.author !== 'Cat Cursor' ? meta.author : 'PawCursor',
    description: def.descriptionZh,
    descriptionEn: def.descriptionEn || meta.description,
    kind: 'rig',
    voice: meta.voice,
    nestStyle: meta.nestStyle,
    gait: meta.gait,
    actionsCount: meta.actions?.length ?? 0,
    builtin: def.builtin,
    official: true,
    tomlText,
    likes: 0,
    downloads: 0,
    createdAt: def.createdAt,
  };
});

wasm.engine_free(engine);

const out = `// Auto-generated by web/scripts/sync-assets.mjs from pets/, examples/pets/, and skills/
import type { MarketplacePet } from '../types/pet';

export const SEED_PETS: MarketplacePet[] = ${JSON.stringify(seedPets, null, 2)};
`;

fs.writeFileSync(path.join(webDir, 'src', 'data', 'seedPets.ts'), out, 'utf8');

const officialIds = seedPets.map((pet) => pet.id);
const officialPetsApiOut = `// Auto-generated by web/scripts/sync-assets.mjs
export const OFFICIAL_STATS_PREFIX = 'official:';

const OFFICIAL_PET_IDS = new Set<string>(${JSON.stringify(officialIds, null, 2)});

export function isOfficialPetId(id: string): boolean {
  return OFFICIAL_PET_IDS.has(id);
}

export function isOfficialStatsRowId(id: string): boolean {
  return id.startsWith(OFFICIAL_STATS_PREFIX);
}

export function toOfficialStatsRowId(id: string): string {
  return \`\${OFFICIAL_STATS_PREFIX}\${id}\`;
}

export function fromOfficialStatsRowId(rowId: string): string {
  return rowId.slice(OFFICIAL_STATS_PREFIX.length);
}
`;

fs.mkdirSync(path.join(webDir, 'api', '_lib'), { recursive: true });
fs.writeFileSync(path.join(webDir, 'api', '_lib', 'officialPets.ts'), officialPetsApiOut, 'utf8');

console.log(`Synced ${fs.readdirSync(audioDst).length} audio cues, SKILL.md, and ${seedPets.length} seed pets.`);
