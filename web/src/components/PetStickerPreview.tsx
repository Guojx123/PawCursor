import { useEffect, useState } from 'react';
import type { WasmPetEngine } from '../engine/wasmEngine';
import type { MarketplacePet } from '../types/pet';

interface Props {
  engine: WasmPetEngine | null;
  pet: MarketplacePet;
  mode?: 0 | 1 | 2 | 3;
  sizePx?: number;
  className?: string;
  alt?: string;
}

/**
 * Renders a crisp die-cut sticker preview of any rig or sprite pet
 * using the shared offscreen WebGL2 renderer inside WasmPetEngine.
 */
export function PetStickerPreview({ engine, pet, mode = 3, sizePx = 280, className = '', alt }: Props) {
  const [src, setSrc] = useState<string | null>(pet.previewUrl && mode === 3 ? pet.previewUrl : null);

  useEffect(() => {
    let cancelled = false;
    if (pet.previewUrl && mode === 3 && !pet.tomlText) {
      setSrc(pet.previewUrl);
      return;
    }
    if (!engine) return;

    const run = async () => {
      const cacheKey = `${pet.id}:${pet.createdAt}`;
      if (pet.tomlText) {
        const rendered = engine.renderTomlPreview(pet.tomlText, mode, sizePx, cacheKey);
        if (!cancelled && rendered) setSrc(rendered);
      }
    };

    void run();
    return () => {
      cancelled = true;
    };
  }, [engine, pet, mode, sizePx]);

  if (!src) {
    return (
      <div
        className={`flex items-center justify-center rounded-xl bg-[var(--bg-subtle)] text-[var(--text-secondary)] type-sm ${className}`}
        aria-label={alt || pet.name}
      >
        <span className="h-6 w-6 rounded-full border-2 border-[var(--border-strong)] border-t-[var(--accent)] animate-spin" />
      </div>
    );
  }

  return (
    <img
      src={src}
      alt={alt || pet.name}
      draggable={false}
      className={`select-none object-contain ${className}`}
    />
  );
}
