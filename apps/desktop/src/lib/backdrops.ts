import type { CSSProperties } from 'react';
import type { BackdropId } from '../types/api';

export interface BackdropMeta {
  id: Exclude<BackdropId, 'custom'>;
  label: string;
  swatch: string;
}

export const BUILTIN_BACKDROPS: BackdropMeta[] = [
  { id: 'midnight', label: '深夜暗场', swatch: 'linear-gradient(135deg,#0f172a,#1e293b,#090d16)' },
  { id: 'snow', label: '雪地高亮', swatch: 'linear-gradient(135deg,#e2e8f0,#f8fafc,#cbd5e1)' },
  { id: 'texture', label: '高对比纹理', swatch: 'linear-gradient(135deg,#334155,#f59e0b44,#1e293b)' },
  { id: 'cinema', label: '纯黑影院', swatch: 'linear-gradient(135deg,#050608,#0b0d11,#000000)' },
];

const BACKDROP_STYLES: Record<Exclude<BackdropId, 'custom'>, CSSProperties> = {
  cinema: {
    background: 'radial-gradient(ellipse 72% 72% at 50% 45%, #101319 0%, #020304 100%)',
  },
  midnight: {
    background: [
      'radial-gradient(ellipse 75% 75% at 50% 50%, rgba(0,0,0,0) 38%, rgba(0,0,0,0.42) 100%)',
      'radial-gradient(circle 4.5% at 14% 66%, rgba(255,200,120,0.09) 0%, rgba(255,200,120,0) 100%)',
      'radial-gradient(circle 3.2% at 42% 69%, rgba(130,190,255,0.10) 0%, rgba(130,190,255,0) 100%)',
      'radial-gradient(circle 5.5% at 64% 65%, rgba(255,170,90,0.08) 0%, rgba(255,170,90,0) 100%)',
      'radial-gradient(circle 3.8% at 86% 62%, rgba(255,220,160,0.10) 0%, rgba(255,220,160,0) 100%)',
      'radial-gradient(ellipse 46% 46% at 25% 28%, rgba(148,197,255,0.22) 0%, rgba(148,197,255,0) 100%)',
      'radial-gradient(ellipse 42% 42% at 74% 72%, rgba(245,158,11,0.18) 0%, rgba(245,158,11,0) 100%)',
      'linear-gradient(180deg, rgba(5,8,14,0) 0%, rgba(5,8,14,0) 70%, rgba(5,8,14,0.48) 100%)',
      'linear-gradient(180deg, #07111f 0%, #13243b 55%, #0b1018 100%)',
    ].join(', '),
  },
  snow: {
    background: [
      'radial-gradient(ellipse 72% 72% at 50% 50%, rgba(0,0,0,0) 44%, rgba(15,23,42,0.14) 100%)',
      'radial-gradient(ellipse 52% 45% at 50% 82%, rgba(255,255,255,0.92) 0%, rgba(255,255,255,0) 100%)',
      'linear-gradient(160deg, #cfdbe8 0%, #eef3f8 42%, #f8fafc 75%, #dce5ef 100%)',
    ].join(', '),
  },
  texture: {
    background: [
      'radial-gradient(ellipse 72% 72% at 50% 50%, rgba(0,0,0,0) 40%, rgba(0,0,0,0.28) 100%)',
      'linear-gradient(135deg, rgba(245,158,11,0.18) 0%, rgba(15,23,42,0.06) 50%, rgba(56,189,248,0.18) 100%)',
      'repeating-conic-gradient(rgba(15,23,42,0.34) 0% 25%, rgba(248,250,252,0.22) 0% 50%) 0 0 / 56px 56px',
      'linear-gradient(135deg, #1f2937 0%, #cbd5e1 50%, #0f172a 100%)',
    ].join(', '),
  },
};

/** Pure CSS film-scene backdrops (zero GPU `<canvas>` allocation). */
export function getBackdropStyle(id: Exclude<BackdropId, 'custom'>): CSSProperties {
  return BACKDROP_STYLES[id];
}
