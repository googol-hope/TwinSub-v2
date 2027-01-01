import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  ImagePlus,
  Maximize2,
  Minimize2,
  MoveVertical,
} from 'lucide-react';
import { BUILTIN_BACKDROPS, getBackdropStyle } from '../lib/backdrops';
import { renderPreviewFrame } from '../lib/tauriApi';
import type {
  BackdropId,
  CompareMode,
  FileSummaryDto,
  PresetV2,
} from '../types/api';
import type { FileScopeState } from '../store/useWorkspace';
import { MissingFontToast } from './MissingFontToast';
import { ReviewDrawer } from './ReviewDrawer';

interface PreviewStageProps {
  isTauri: boolean;
  activeFile: FileSummaryDto | null;
  activeScope: FileScopeState;
  activeEventId: number;
  onSelectEvent: (id: number) => void;
  onUpdateScope: (updater: (prev: FileScopeState) => FileScopeState) => void;
  preset: PresetV2;
  onUpdateMarginBottom: (val: number, recordUndo: boolean) => void;
  backdropId: BackdropId;
  onBackdropChange: (id: BackdropId) => void;
  customBackdropUrl: string | null;
  onCustomBackdropChange: (url: string | null) => void;
  compareMode: CompareMode;
  zoomFocus: boolean;
  onToggleZoomFocus: () => void;
  reviewOpen: boolean;
  onSetReviewOpen: (open: boolean) => void;
  systemFonts: string[];
  onApplyTempFontOverride: (orig: string, replacement: string) => void;
  onRefreshFonts: () => void;
}

const NORMAL_MAX_W = 1280;
const NORMAL_MAX_H = 720;
const FOCUS_MAX_W = 1920;
const FOCUS_MAX_H = 1080;
const MAX_STAGE_CSS_W = 1024;
const VIEWPORT_PAD_X = 32;
const VIEWPORT_PAD_Y = 8;

function toEvenDim(v: number): number {
  const rounded = Math.round(v / 2) * 2;
  return Math.max(64, rounded);
}

/** Fit `aspect` (w / h) inside `(maxW, maxH)` while preserving exact aspect ratio. */
function fitAspectIntoBox(
  aspect: number,
  maxW: number,
  maxH: number,
): { w: number; h: number } {
  if (maxW <= 0 || maxH <= 0 || aspect <= 0) return { w: 0, h: 0 };
  if (maxW / maxH > aspect) {
    const h = maxH;
    const w = h * aspect;
    return { w, h };
  }
  const w = maxW;
  const h = w / aspect;
  return { w, h };
}

/**
 * Compute optimal rasterization resolution for libass.
 * NOTE: PlayRes ONLY determines aspect ratio here — we never cap down to PlayRes
 * (e.g. legacy 384x288 ASS subtitles render crisply at physical display resolution up to 960x720 / 1440x1080).
 */
function computeRenderSize(
  aspect: number,
  boxW: number,
  boxH: number,
  zoomFocus: boolean,
): { width: number; height: number } {
  if (zoomFocus) {
    const fit = fitAspectIntoBox(aspect, FOCUS_MAX_W, FOCUS_MAX_H);
    return { width: toEvenDim(fit.w), height: toEvenDim(fit.h) };
  }
  if (boxW <= 0 || boxH <= 0) {
    const fit = fitAspectIntoBox(aspect, NORMAL_MAX_W, NORMAL_MAX_H);
    return { width: toEvenDim(fit.w), height: toEvenDim(fit.h) };
  }
  const effDpr = Math.min(Math.max(window.devicePixelRatio || 1, 1), 2);
  const desiredW = boxW * effDpr;
  const desiredH = boxH * effDpr;
  const fitScale = Math.min(1, NORMAL_MAX_W / desiredW, NORMAL_MAX_H / desiredH);
  return {
    width: toEvenDim(desiredW * fitScale),
    height: toEvenDim(desiredH * fitScale),
  };
}

export function PreviewStage({
  isTauri,
  activeFile,
  activeScope,
  activeEventId,
  onSelectEvent,
  onUpdateScope,
  preset,
  onUpdateMarginBottom,
  backdropId,
  onBackdropChange,
  customBackdropUrl,
  onCustomBackdropChange,
  compareMode,
  zoomFocus,
  onToggleZoomFocus,
  reviewOpen,
  onSetReviewOpen,
  systemFonts,
  onApplyTempFontOverride,
  onRefreshFonts,
}: PreviewStageProps) {
  const stageViewportRef = useRef<HTMLDivElement | null>(null);
  const afterCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const beforeCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const stageBoxRef = useRef<HTMLDivElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [splitPct, setSplitPct] = useState(50);
  const [draggingSplit, setDraggingSplit] = useState(false);
  const [draggingMargin, setDraggingMargin] = useState(false);
  const [viewportSize, setViewportSize] = useState<{ w: number; h: number }>({ w: 0, h: 0 });
  const [renderSize, setRenderSize] = useState<{ width: number; height: number }>({
    width: 1280,
    height: 720,
  });
  const [renderStats, setRenderStats] = useState<{
    us: number;
    microBytes: number;
    activeCount: number;
  }>({ us: 0, microBytes: 0, activeCount: 1 });
  const [missingFonts, setMissingFonts] = useState<string[]>([]);
  const [crashNotice, setCrashNotice] = useState<string | null>(null);

  const dismissedMissingRef = useRef<string>('');
  const genCounter = useRef(0);
  const marginDragStart = useRef<{ y: number; startMargin: number } | null>(null);
  const resizeDebounceRef = useRef<number | null>(null);
  const lastAspectFocusRef = useRef<string>('');

  const canvasW = activeFile?.playRes.effectiveX || 1920;
  const canvasH = activeFile?.playRes.effectiveY || 1080;
  const aspect = canvasW / Math.max(1, canvasH);

  const events = activeFile?.events ?? [];
  const currentIdx = Math.max(
    0,
    events.findIndex((e) => e.id === activeEventId),
  );
  const currentEvent = events[currentIdx] ?? null;

  // Observe viewport container & DPR changes to size stage box without vertical clipping
  useEffect(() => {
    const el = stageViewportRef.current;
    if (!el) return;

    const measure = () => {
      const rect = el.getBoundingClientRect();
      const availW = Math.max(0, Math.min(MAX_STAGE_CSS_W, Math.floor(rect.width - VIEWPORT_PAD_X)));
      const availH = Math.max(0, Math.floor(rect.height - VIEWPORT_PAD_Y));
      setViewportSize((prev) =>
        Math.abs(prev.w - availW) < 1 && Math.abs(prev.h - availH) < 1
          ? prev
          : { w: availW, h: availH },
      );
    };

    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    window.addEventListener('resize', measure);
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', measure);
    };
  }, []);

  const fittedStage = fitAspectIntoBox(aspect, viewportSize.w, viewportSize.h);
  const boxW = Math.floor(fittedStage.w);
  const boxH = Math.floor(fittedStage.h);

  // Compute crisp libass render size (immediate on PlayRes / zoomFocus change, debounced on resize)
  useEffect(() => {
    const key = `${canvasW}x${canvasH}:${zoomFocus}`;
    const immediate = lastAspectFocusRef.current !== key;
    lastAspectFocusRef.current = key;

    const apply = () => {
      const next = computeRenderSize(aspect, boxW, boxH, zoomFocus);
      setRenderSize((prev) =>
        Math.abs(prev.width - next.width) < 2 && Math.abs(prev.height - next.height) < 2
          ? prev
          : next,
      );
    };

    if (resizeDebounceRef.current) {
      window.clearTimeout(resizeDebounceRef.current);
      resizeDebounceRef.current = null;
    }

    if (immediate) {
      apply();
    } else {
      resizeDebounceRef.current = window.setTimeout(apply, 80);
    }

    return () => {
      if (resizeDebounceRef.current) {
        window.clearTimeout(resizeDebounceRef.current);
        resizeDebounceRef.current = null;
      }
    };
  }, [aspect, canvasW, canvasH, boxW, boxH, zoomFocus]);

  // Paint binary dirty-rect straight RGBA onto target overlay canvas without extra copy when aligned
  const paintOverlay = useCallback(
    (
      cvs: HTMLCanvasElement | null,
      w: number,
      h: number,
      dx: number,
      dy: number,
      dw: number,
      dh: number,
      rgba: Uint8ClampedArray,
    ) => {
      if (!cvs) return;
      if (cvs.width !== w || cvs.height !== h) {
        cvs.width = w;
        cvs.height = h;
      }
      const ctx = cvs.getContext('2d');
      if (!ctx) return;
      ctx.clearRect(0, 0, w, h);
      const expected = dw * dh * 4;
      if (dw > 0 && dh > 0 && rgba.length >= expected) {
        let imgData: ImageData;
        if (rgba.length === expected && rgba.buffer instanceof ArrayBuffer) {
          imgData = new ImageData(rgba as Uint8ClampedArray<ArrayBuffer>, dw, dh);
        } else {
          const copy = new Uint8ClampedArray(expected);
          copy.set(rgba.subarray(0, expected));
          imgData = new ImageData(copy, dw, dh);
        }
        ctx.putImageData(imgData, dx, dy);
      }
    },
    [],
  );

  // Unified single rAF render pipeline (prevents after/before generation races in split mode)
  useEffect(() => {
    if (!isTauri || !activeFile || !currentEvent) return;
    let cancelled = false;
    const rafId = window.requestAnimationFrame(async () => {
      try {
        if (compareMode !== 'before') {
          const afterGen = ++genCounter.current;
          const afterRes = await renderPreviewFrame({
            generation: afterGen,
            fileId: activeFile.id,
            eventId: currentEvent.id,
            variant: 'after',
            width: renderSize.width,
            height: renderSize.height,
            preset,
            selectedStyles: activeScope.selectedStyles,
            excludedEvents: activeScope.excludedEvents,
            orderOverrides: activeScope.orderOverrides,
            mode: activeScope.mode,
            refreshFonts: false,
          });
          if (cancelled || afterRes.meta.generation < genCounter.current) return;

          paintOverlay(
            afterCanvasRef.current,
            afterRes.meta.canvasWidth,
            afterRes.meta.canvasHeight,
            afterRes.meta.dirtyX,
            afterRes.meta.dirtyY,
            afterRes.meta.dirtyWidth,
            afterRes.meta.dirtyHeight,
            afterRes.rgba,
          );
          setRenderStats({
            us: afterRes.meta.renderTimeUs,
            microBytes: afterRes.meta.microAssBytes,
            activeCount: afterRes.meta.activeCount,
          });
          const mfKey = afterRes.meta.missingFonts.join('|');
          if (mfKey !== dismissedMissingRef.current) {
            setMissingFonts(afterRes.meta.missingFonts);
          }
          if (afterRes.meta.recoveredFromCrash) {
            setCrashNotice(
              '检测到异常渲染数据，渲染子进程已自动隔离重启，主界面与编辑状态 100% 安全。',
            );
          } else {
            setCrashNotice(null);
          }
        }

        if (compareMode !== 'after' && !cancelled) {
          const beforeGen = ++genCounter.current;
          const beforeRes = await renderPreviewFrame({
            generation: beforeGen,
            fileId: activeFile.id,
            eventId: currentEvent.id,
            variant: 'before',
            width: renderSize.width,
            height: renderSize.height,
            preset,
            selectedStyles: activeScope.selectedStyles,
            excludedEvents: activeScope.excludedEvents,
            orderOverrides: activeScope.orderOverrides,
            mode: activeScope.mode,
            refreshFonts: false,
          });
          if (cancelled || beforeRes.meta.generation < genCounter.current) return;

          paintOverlay(
            beforeCanvasRef.current,
            beforeRes.meta.canvasWidth,
            beforeRes.meta.canvasHeight,
            beforeRes.meta.dirtyX,
            beforeRes.meta.dirtyY,
            beforeRes.meta.dirtyWidth,
            beforeRes.meta.dirtyHeight,
            beforeRes.rgba,
          );
        }
      } catch (err) {
        const msg = String(err);
        if (!msg.includes('superseded') && !cancelled) {
          setCrashNotice(`预览渲染提示：${msg}`);
        }
      }
    });

    return () => {
      cancelled = true;
      window.cancelAnimationFrame(rafId);
    };
  }, [
    isTauri,
    activeFile,
    currentEvent,
    compareMode,
    renderSize.width,
    renderSize.height,
    preset,
    activeScope,
    paintOverlay,
  ]);

  // Global mouse listeners for Split Bar and Direct Margin Drag
  useEffect(() => {
    if (!draggingSplit && !draggingMargin) return;
    const onMove = (e: MouseEvent) => {
      const box = stageBoxRef.current?.getBoundingClientRect();
      if (!box) return;
      if (draggingSplit) {
        const pct = ((e.clientX - box.left) / box.width) * 100;
        setSplitPct(Math.max(4, Math.min(96, pct)));
      } else if (draggingMargin && marginDragStart.current) {
        const scaleY = preset.referenceCanvas.height / Math.max(1, box.height);
        const deltaPx = (marginDragStart.current.y - e.clientY) * scaleY;
        const nextVal = Math.max(
          0,
          Math.min(400, Math.round(marginDragStart.current.startMargin + deltaPx)),
        );
        onUpdateMarginBottom(nextVal, false);
      }
    };
    const onUp = () => {
      if (draggingMargin) {
        onUpdateMarginBottom(preset.layout.marginBottom, true);
      }
      setDraggingSplit(false);
      setDraggingMargin(false);
      marginDragStart.current = null;
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    return () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
  }, [draggingSplit, draggingMargin, preset, onUpdateMarginBottom]);

  const handleImageFile = (file: File | undefined) => {
    if (!file || !file.type.startsWith('image/')) return;
    const reader = new FileReader();
    reader.onload = () => {
      onCustomBackdropChange(String(reader.result));
      onBackdropChange('custom');
    };
    reader.readAsDataURL(file);
  };

  const marginLineBottomPct =
    (preset.layout.marginBottom / Math.max(1, preset.referenceCanvas.height)) * 100;

  return (
    <main
      className="relative flex min-w-0 flex-1 flex-col overflow-hidden"
      style={{ backgroundColor: 'var(--bg-app)' }}
    >
      {/* Stage Top Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-1.5 px-4 py-2 shrink-0">
        <div className="flex flex-wrap items-center gap-1.5">
          {BUILTIN_BACKDROPS.map((b) => (
            <button
              key={b.id}
              onClick={() => onBackdropChange(b.id)}
              className="flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium transition cursor-pointer"
              style={{
                backgroundColor: backdropId === b.id ? 'var(--bg-panel)' : 'transparent',
                borderColor: backdropId === b.id ? 'var(--accent)' : 'var(--border-subtle)',
                color: backdropId === b.id ? 'var(--text-primary)' : 'var(--text-secondary)',
              }}
            >
              <span
                className="h-2.5 w-2.5 rounded-full border border-white/20"
                style={{ background: b.swatch }}
              />
              {b.label}
            </button>
          ))}
          <button
            onClick={() => fileInputRef.current?.click()}
            className="flex items-center gap-1 rounded-full border px-2.5 py-1 text-[11px] transition hover:border-amber-400/50 cursor-pointer"
            style={{
              backgroundColor: backdropId === 'custom' ? 'var(--accent-soft)' : 'transparent',
              borderColor: backdropId === 'custom' ? 'var(--accent)' : 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <ImagePlus className="h-3 w-3" />
            自定义底图
          </button>
          <input
            ref={fileInputRef}
            type="file"
            accept="image/*"
            className="hidden"
            onChange={(e) => handleImageFile(e.target.files?.[0])}
          />
        </div>

        <button
          onClick={onToggleZoomFocus}
          className="flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium transition cursor-pointer"
          style={{
            backgroundColor: zoomFocus ? 'var(--accent-soft)' : 'var(--bg-panel)',
            borderColor: zoomFocus ? 'var(--accent)' : 'var(--border-subtle)',
            color: zoomFocus ? 'var(--accent)' : 'var(--text-secondary)',
          }}
        >
          {zoomFocus ? <Minimize2 className="h-3 w-3" /> : <Maximize2 className="h-3 w-3" />}
          {zoomFocus ? '完整画布' : '聚焦描边'}
        </button>
      </div>

      {/* Hero Preview Viewport */}
      <div
        ref={stageViewportRef}
        className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden px-4 pb-2"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          const imgFile = Array.from(e.dataTransfer.files).find((f) =>
            f.type.startsWith('image/'),
          );
          if (imgFile) handleImageFile(imgFile);
        }}
      >
        <div
          ref={stageBoxRef}
          onMouseDown={(e) => {
            if ((e.target as HTMLElement).dataset.role === 'split-handle') return;
            setDraggingMargin(true);
            marginDragStart.current = {
              y: e.clientY,
              startMargin: preset.layout.marginBottom,
            };
          }}
          className="relative overflow-hidden rounded-xl border shadow-2xl select-none"
          style={
            boxW > 0 && boxH > 0
              ? {
                  width: boxW,
                  height: boxH,
                  borderColor: 'var(--border-strong)',
                  cursor: draggingMargin ? 'ns-resize' : 'grab',
                  transform: zoomFocus ? 'scale(1.65) translateY(-18%)' : 'none',
                  transition: draggingMargin
                    ? 'none'
                    : 'transform 220ms cubic-bezier(0.22,1,0.36,1)',
                }
              : {
                  width: '100%',
                  maxWidth: MAX_STAGE_CSS_W,
                  aspectRatio: `${canvasW} / ${canvasH}`,
                  borderColor: 'var(--border-strong)',
                  cursor: draggingMargin ? 'ns-resize' : 'grab',
                }
          }
          title="上下拖动可实时调整字幕底边距 (marginBottom)"
        >
          {/* Backdrop: pure CSS or native <img> (zero GPU canvas allocation) */}
          {backdropId === 'custom' && customBackdropUrl ? (
            <img
              src={customBackdropUrl}
              alt=""
              draggable={false}
              className="pointer-events-none absolute inset-0 h-full w-full object-cover"
            />
          ) : (
            <div
              className="pointer-events-none absolute inset-0 h-full w-full"
              style={getBackdropStyle(backdropId === 'custom' ? 'midnight' : backdropId)}
            />
          )}

          {/* Before layer (mounted only when needed) */}
          {compareMode !== 'after' && (
            <canvas
              ref={beforeCanvasRef}
              className="pointer-events-none absolute inset-0 h-full w-full"
              style={{
                clipPath:
                  compareMode === 'split' ? `inset(0 ${100 - splitPct}% 0 0)` : undefined,
              }}
            />
          )}

          {/* After layer (mounted only when needed) */}
          {compareMode !== 'before' && (
            <canvas
              ref={afterCanvasRef}
              className="pointer-events-none absolute inset-0 h-full w-full"
              style={{
                clipPath: compareMode === 'split' ? `inset(0 0 0 ${splitPct}%)` : undefined,
              }}
            />
          )}

          {/* Browser-only preview fallback label (when opened outside Tauri) */}
          {!isTauri && currentEvent && (
            <div
              className="pointer-events-none absolute inset-x-0 flex flex-col items-center px-6 text-center"
              style={{ bottom: `${marginLineBottomPct}%` }}
            >
              <div
                className="rounded px-2 py-0.5 leading-tight"
                style={{
                  color: preset.chinese.color,
                  fontFamily: preset.chinese.font,
                  fontSize: 'clamp(16px, 2.3vw, 34px)',
                  fontWeight: preset.chinese.bold ? 700 : 400,
                  fontStyle: preset.chinese.italic ? 'italic' : 'normal',
                  textShadow: '0 2px 6px rgba(0,0,0,0.85)',
                  backgroundColor: preset.layout.backgroundBox.enabled
                    ? `rgba(0,0,0,${preset.layout.backgroundBox.opacity})`
                    : 'transparent',
                }}
              >
                {currentEvent.visibleText.split('\n')[0]}
              </div>
              {currentEvent.visibleText.split('\n')[1] && (
                <div
                  className="mt-0.5 leading-tight"
                  style={{
                    color: preset.english.color,
                    fontFamily: preset.english.font,
                    fontSize: 'clamp(11px, 1.45vw, 21px)',
                    fontWeight: preset.english.bold ? 700 : 400,
                    fontStyle: preset.english.italic ? 'italic' : 'normal',
                    textShadow: '0 1px 4px rgba(0,0,0,0.85)',
                  }}
                >
                  {currentEvent.visibleText.split('\n')[1]}
                </div>
              )}
            </div>
          )}

          {/* Margin guide ruler while dragging */}
          {draggingMargin && (
            <div
              className="pointer-events-none absolute inset-x-0 border-t border-dashed border-amber-400"
              style={{ bottom: `${marginLineBottomPct}%` }}
            >
              <span className="absolute right-3 -top-5 inline-flex items-center gap-1 rounded bg-amber-500 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-slate-950 shadow">
                <MoveVertical className="h-2.5 w-2.5" />
                marginBottom: {Math.round(preset.layout.marginBottom)}px
              </span>
            </div>
          )}

          {/* Split comparison draggable handle */}
          {compareMode === 'split' && (
            <div
              data-role="split-handle"
              onMouseDown={(e) => {
                e.stopPropagation();
                setDraggingSplit(true);
              }}
              className="absolute inset-y-0 z-10 w-0.5 cursor-ew-resize bg-amber-400 shadow-[0_0_8px_rgba(245,158,11,0.8)]"
              style={{ left: `${splitPct}%` }}
            >
              <div className="absolute top-1/2 left-1/2 flex h-7 w-7 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full bg-amber-400 text-[10px] font-bold text-slate-950 shadow-lg">
                ⇆
              </div>
              <span className="pointer-events-none absolute top-3 -left-12 rounded bg-black/80 px-1.5 py-0.5 text-[10px] text-white">
                原字幕
              </span>
              <span className="pointer-events-none absolute top-3 left-3 rounded bg-amber-500/95 px-1.5 py-0.5 text-[10px] font-semibold text-slate-950">
                新样式
              </span>
            </div>
          )}

          {/* Non-blocking missing font toast */}
          <MissingFontToast
            missingFonts={missingFonts}
            systemFonts={systemFonts}
            onApplyTempOverride={onApplyTempFontOverride}
            onRefreshFonts={onRefreshFonts}
            onDismiss={() => {
              dismissedMissingRef.current = missingFonts.join('|');
              setMissingFonts([]);
            }}
          />

          {/* Worker isolation recovery banner */}
          {crashNotice && (
            <div className="absolute left-3 top-3 z-20 max-w-sm rounded-lg border border-sky-400/40 bg-slate-950/92 px-3 py-2 text-[11px] text-sky-200">
              {crashNotice}
            </div>
          )}
        </div>
      </div>

      {/* Compact Bottom Transport Strip */}
      <footer
        className="flex h-11 shrink-0 items-center justify-between border-t px-4 text-xs"
        style={{
          backgroundColor: 'var(--bg-panel)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center gap-2">
          <button
            disabled={currentIdx <= 0}
            onClick={() => events[currentIdx - 1] && onSelectEvent(events[currentIdx - 1].id)}
            className="rounded-md border p-1 transition disabled:opacity-30 cursor-pointer disabled:cursor-default"
            style={{ borderColor: 'var(--border-subtle)' }}
            title="上一句"
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </button>
          <span className="font-mono text-[11px]" style={{ color: 'var(--text-secondary)' }}>
            {currentEvent
              ? `#${currentEvent.id} · ${currentEvent.startStr} → ${currentEvent.endStr}`
              : '未选择条目'}
          </span>
          <button
            disabled={currentIdx >= events.length - 1}
            onClick={() => events[currentIdx + 1] && onSelectEvent(events[currentIdx + 1].id)}
            className="rounded-md border p-1 transition disabled:opacity-30 cursor-pointer disabled:cursor-default"
            style={{ borderColor: 'var(--border-subtle)' }}
            title="下一句"
          >
            <ChevronRight className="h-3.5 w-3.5" />
          </button>
          {renderStats.activeCount > 1 && (
            <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] text-sky-400">
              同轴重叠 {renderStats.activeCount} 条
            </span>
          )}
        </div>

        <div className="flex items-center gap-2">
          {isTauri && renderStats.us > 0 && (
            <span
              className="hidden sm:inline-flex items-center rounded px-2 py-0.5 font-mono text-[10px]"
              style={{
                backgroundColor: 'var(--bg-input)',
                color: 'var(--text-muted)',
              }}
              title={`libass 独立渲染子进程单帧耗时 · 渲染分辨率 ${renderSize.width}×${renderSize.height} · Micro-ASS 体积`}
            >
              {(renderStats.us / 1000).toFixed(2)} ms · {renderSize.width}×{renderSize.height} ·{' '}
              {renderStats.microBytes} B
            </span>
          )}

          {activeFile && (
            <button
              onClick={() => onSetReviewOpen(!reviewOpen)}
              className="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium transition cursor-pointer"
              style={{
                backgroundColor:
                  activeFile.needsConfirmationCount > 0
                    ? 'rgba(245, 158, 11, 0.14)'
                    : 'var(--bg-input)',
                borderColor:
                  activeFile.needsConfirmationCount > 0
                    ? 'rgba(245, 158, 11, 0.4)'
                    : 'var(--border-subtle)',
                color:
                  activeFile.needsConfirmationCount > 0
                    ? 'var(--accent)'
                    : 'var(--text-secondary)',
              }}
            >
              <AlertTriangle className="h-3 w-3" />
              {activeFile.needsConfirmationCount > 0
                ? `${activeFile.needsConfirmationCount} 条需确认`
                : '查看核查列表'}
            </button>
          )}
        </div>
      </footer>

      {/* Upward Slide-over Review Drawer */}
      <ReviewDrawer
        open={reviewOpen}
        events={events}
        scope={activeScope}
        activeEventId={activeEventId}
        onSelectEvent={onSelectEvent}
        onUpdateScope={onUpdateScope}
        onClose={() => onSetReviewOpen(false)}
      />
    </main>
  );
}
