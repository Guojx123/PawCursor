export type PetKind = 'rig';

type NestStyleName = 'cushion' | 'box' | 'basket' | 'grass' | 'cloud' | 'pad';

export interface PetActionMeta {
  on: string;
  seconds: number;
  say: string;
  effect?: string | null;
}

export interface PetValidationResult {
  ok: boolean;
  error?: string;
  id?: string;
  name?: string;
  author?: string;
  description?: string;
  voice?: string;
  kind?: PetKind;
  morphology?: string;
  nestStyle?: NestStyleName;
  nestBadge?: string;
  gait?: string;
  partsCount?: number;
  marksCount?: number;
  actions?: PetActionMeta[];
  warnings?: string[];
}

export interface MarketplacePet {
  id: string;
  slug: string;
  name: string;
  author: string;
  description: string;
  descriptionEn?: string;
  kind: PetKind;
  voice: string;
  nestStyle: NestStyleName | string;
  gait: string;
  actionsCount: number;
  builtin?: boolean;
  official?: boolean;
  tomlText?: string;
  previewUrl?: string;
  likes: number;
  downloads: number;
  createdAt: string;
}

export interface EngineSettings {
  petId: string;
  sizePercent: number;
  replaceCursor: boolean;
  yarnEnabled: boolean;
  soundEnabled: boolean;
  swipeToNest: boolean;
  visible: boolean;
}

export interface EngineTelemetry {
  catX: number;
  catY: number;
  nestOpen: number;
  isResting: boolean;
  isSettledInNest: boolean;
  activity: number;
  posture: number;
}
