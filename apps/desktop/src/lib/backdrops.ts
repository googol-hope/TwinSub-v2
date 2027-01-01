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

/** Draw crisp procedural film-scene backdrops with zero large static assets. */
export function drawProceduralBackdrop(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  id: Exclude<BackdropId, 'custom'>,
): void {
  ctx.save();
  if (id === 'cinema') {
    const grad = ctx.createRadialGradient(w * 0.5, h * 0.45, h * 0.1, w * 0.5, h * 0.5, w * 0.72);
    grad.addColorStop(0, '#101319');
    grad.addColorStop(1, '#020304');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);
    ctx.restore();
    return;
  }

  if (id === 'midnight') {
    const sky = ctx.createLinearGradient(0, 0, 0, h);
    sky.addColorStop(0, '#07111f');
    sky.addColorStop(0.55, '#13243b');
    sky.addColorStop(1, '#0b1018');
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, w, h);

    // Subtle cool moonlight bloom & warm street bokeh
    const moon = ctx.createRadialGradient(w * 0.25, h * 0.28, 10, w * 0.25, h * 0.28, h * 0.45);
    moon.addColorStop(0, 'rgba(148, 197, 255, 0.22)');
    moon.addColorStop(1, 'rgba(148, 197, 255, 0)');
    ctx.fillStyle = moon;
    ctx.fillRect(0, 0, w, h);

    const warm = ctx.createRadialGradient(w * 0.74, h * 0.72, 10, w * 0.74, h * 0.72, h * 0.42);
    warm.addColorStop(0, 'rgba(245, 158, 11, 0.18)');
    warm.addColorStop(1, 'rgba(245, 158, 11, 0)');
    ctx.fillStyle = warm;
    ctx.fillRect(0, 0, w, h);

    // Subtle horizon silhouettes
    ctx.fillStyle = 'rgba(5, 8, 14, 0.52)';
    ctx.beginPath();
    ctx.moveTo(0, h * 0.76);
    ctx.quadraticCurveTo(w * 0.28, h * 0.68, w * 0.55, h * 0.78);
    ctx.quadraticCurveTo(w * 0.82, h * 0.85, w, h * 0.73);
    ctx.lineTo(w, h);
    ctx.lineTo(0, h);
    ctx.closePath();
    ctx.fill();

    // Film bokeh dots
    const dots = [
      [0.14, 0.66, 0.032, 'rgba(255,200,120,0.08)'],
      [0.42, 0.69, 0.022, 'rgba(130,190,255,0.09)'],
      [0.64, 0.65, 0.04, 'rgba(255,170,90,0.07)'],
      [0.86, 0.62, 0.028, 'rgba(255,220,160,0.09)'],
    ] as const;
    for (const [bx, by, br, col] of dots) {
      ctx.beginPath();
      ctx.fillStyle = col;
      ctx.arc(w * bx, h * by, h * br, 0, Math.PI * 2);
      ctx.fill();
    }
    drawCinemaVignette(ctx, w, h, 0.42);
    ctx.restore();
    return;
  }

  if (id === 'snow') {
    const grad = ctx.createLinearGradient(0, 0, w * 0.2, h);
    grad.addColorStop(0, '#cfdbe8');
    grad.addColorStop(0.42, '#eef3f8');
    grad.addColorStop(0.75, '#f8fafc');
    grad.addColorStop(1, '#dce5ef');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Bright glare highlight right behind typical subtitle region to stress-test outlines
    const glare = ctx.createRadialGradient(w * 0.5, h * 0.82, 20, w * 0.5, h * 0.82, w * 0.45);
    glare.addColorStop(0, 'rgba(255, 255, 255, 0.92)');
    glare.addColorStop(1, 'rgba(255, 255, 255, 0)');
    ctx.fillStyle = glare;
    ctx.fillRect(0, 0, w, h);

    ctx.fillStyle = 'rgba(148, 163, 184, 0.22)';
    ctx.beginPath();
    ctx.moveTo(0, h * 0.58);
    ctx.lineTo(w * 0.32, h * 0.42);
    ctx.lineTo(w * 0.62, h * 0.56);
    ctx.lineTo(w * 0.85, h * 0.46);
    ctx.lineTo(w, h * 0.55);
    ctx.lineTo(w, h);
    ctx.lineTo(0, h);
    ctx.closePath();
    ctx.fill();

    drawCinemaVignette(ctx, w, h, 0.14);
    ctx.restore();
    return;
  }

  // 'texture': high-contrast diagonal cinema stripes + warm/cool split to stress-test readability
  const base = ctx.createLinearGradient(0, 0, w, h);
  base.addColorStop(0, '#1f2937');
  base.addColorStop(0.5, '#cbd5e1');
  base.addColorStop(1, '#0f172a');
  ctx.fillStyle = base;
  ctx.fillRect(0, 0, w, h);

  const cell = Math.max(24, Math.round(w / 28));
  for (let y = 0; y < h; y += cell) {
    for (let x = 0; x < w; x += cell) {
      const alt = ((Math.floor(x / cell) + Math.floor(y / cell)) & 1) === 0;
      ctx.fillStyle = alt ? 'rgba(15, 23, 42, 0.34)' : 'rgba(248, 250, 252, 0.22)';
      ctx.fillRect(x, y, cell, cell);
    }
  }
  const amber = ctx.createLinearGradient(0, h * 0.65, w, h);
  amber.addColorStop(0, 'rgba(245, 158, 11, 0.18)');
  amber.addColorStop(0.5, 'rgba(15, 23, 42, 0.05)');
  amber.addColorStop(1, 'rgba(56, 189, 248, 0.18)');
  ctx.fillStyle = amber;
  ctx.fillRect(0, 0, w, h);

  drawCinemaVignette(ctx, w, h, 0.25);
  ctx.restore();
}

function drawCinemaVignette(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  strength: number,
): void {
  const vig = ctx.createRadialGradient(w * 0.5, h * 0.5, h * 0.28, w * 0.5, h * 0.5, w * 0.7);
  vig.addColorStop(0, 'rgba(0,0,0,0)');
  vig.addColorStop(1, `rgba(0,0,0,${strength})`);
  ctx.fillStyle = vig;
  ctx.fillRect(0, 0, w, h);
}
