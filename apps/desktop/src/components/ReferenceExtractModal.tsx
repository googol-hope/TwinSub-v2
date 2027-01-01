import { useEffect, useMemo, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { AlertTriangle, BookmarkPlus, FolderOpen, Pipette, Search, X } from 'lucide-react';
import { extractPresetFromReference, inspectReferenceAss } from '../lib/tauriApi';
import type {
  FileSummaryDto,
  PresetV2,
  ReferenceAssInspectDto,
  ReferenceExtractionResult,
} from '../types/api';

interface ReferenceExtractModalProps {
  workspaceFiles: FileSummaryDto[];
  onClose: () => void;
  onApplyPreset: (preset: PresetV2, saveAsUserPresetName?: string) => void;
}

export function ReferenceExtractModal({
  workspaceFiles,
  onClose,
  onApplyPreset,
}: ReferenceExtractModalProps) {
  const assWorkspaceFiles = useMemo(
    () =>
      workspaceFiles.filter(
        (f) => f.sourceFormat === 'ass' || f.sourceFormat === 'ssa',
      ),
    [workspaceFiles],
  );

  const [sourceKind, setSourceKind] = useState<'file' | 'workspace'>('workspace');
  const [extPath, setExtPath] = useState<string | null>(null);
  const [workspaceId, setWorkspaceId] = useState<string>(assWorkspaceFiles[0]?.id ?? '');
  const [inspect, setInspect] = useState<ReferenceAssInspectDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [tab, setTab] = useState<'event' | 'styles'>('event');
  const [search, setSearch] = useState('');
  const [selectedEventId, setSelectedEventId] = useState<number | null>(null);
  const [zhStyle, setZhStyle] = useState<string>('');
  const [enStyle, setEnStyle] = useState<string>('');
  const [result, setResult] = useState<ReferenceExtractionResult | null>(null);
  const [presetName, setPresetName] = useState('');

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const loadSource = async (path: string | null, fileId: string | null) => {
    if (!path && !fileId) return;
    setLoading(true);
    setError(null);
    setResult(null);
    try {
      const dto = await inspectReferenceAss({ path, fileId, encoding: null });
      setInspect(dto);
      setSelectedEventId(dto.events[0]?.id ?? null);
      setZhStyle(dto.styles[0]?.name ?? '');
      setEnStyle(dto.styles[1]?.name ?? dto.styles[0]?.name ?? '');
    } catch (e) {
      setError(String(e));
      setInspect(null);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (sourceKind === 'workspace' && workspaceId) {
      loadSource(null, workspaceId);
    } else if (sourceKind === 'file' && extPath) {
      loadSource(extPath, null);
    }
  }, [sourceKind, workspaceId, extPath]);

  useEffect(() => {
    if (!inspect) return;
    const reqPath = sourceKind === 'file' ? extPath : null;
    const reqId = sourceKind === 'workspace' ? workspaceId : null;
    if (!reqPath && !reqId) return;

    if (tab === 'event' && selectedEventId === null) return;
    if (tab === 'styles' && (!zhStyle || !enStyle)) return;

    let cancelled = false;
    extractPresetFromReference({
      path: reqPath,
      fileId: reqId,
      encoding: null,
      nameOverride: null,
      target:
        tab === 'event'
          ? { mode: 'event', eventId: selectedEventId! }
          : { mode: 'styles', zhStyle, enStyle },
    })
      .then((res) => {
        if (cancelled) return;
        setResult(res);
        setPresetName(res.preset.name);
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [inspect, tab, selectedEventId, zhStyle, enStyle, sourceKind, extPath, workspaceId]);

  const handleBrowse = async () => {
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: 'ASS / SSA 参考字幕', extensions: ['ass', 'ssa'] }],
    });
    if (typeof picked === 'string') {
      setSourceKind('file');
      setExtPath(picked);
    }
  };

  const filteredEvents = useMemo(() => {
    if (!inspect) return [];
    const q = search.trim().toLowerCase();
    if (!q) return inspect.events;
    return inspect.events.filter(
      (ev) =>
        ev.visibleText.toLowerCase().includes(q) ||
        ev.styleName.toLowerCase().includes(q),
    );
  }, [inspect, search]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
      <div
        className="flex h-[82vh] w-full max-w-4xl flex-col overflow-hidden rounded-xl border shadow-2xl"
        style={{
          backgroundColor: 'var(--bg-panel)',
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-primary)',
        }}
      >
        {/* Header */}
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="flex items-center gap-2">
            <Pipette className="h-4 w-4" style={{ color: 'var(--accent)' }} />
            <span className="text-sm font-semibold">从参考 ASS 吸取样式</span>
          </div>
          <button
            onClick={onClose}
            className="rounded p-1 hover:bg-slate-500/15 cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Source bar */}
        <div
          className="flex flex-wrap items-center gap-2 border-b px-4 py-2.5 text-xs"
          style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}
        >
          <select
            value={sourceKind === 'workspace' ? workspaceId : ''}
            onChange={(e) => {
              setSourceKind('workspace');
              setWorkspaceId(e.target.value);
            }}
            className="rounded-md border px-2 py-1 text-xs outline-none"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            {assWorkspaceFiles.map((f) => (
              <option key={f.id} value={f.id}>
                队列：{f.fileName}
              </option>
            ))}
          </select>
          <button
            onClick={handleBrowse}
            className="flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs cursor-pointer hover:border-amber-400/50"
            style={{
              backgroundColor: 'var(--bg-panel)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <FolderOpen className="h-3.5 w-3.5" />
            选择外部 ASS 文件
          </button>
          {inspect && (
            <span className="ml-auto text-[11px]" style={{ color: 'var(--text-muted)' }}>
              参考画布：{inspect.playRes.effectiveX}×{inspect.playRes.effectiveY}
              {inspect.playRes.wasInferred ? '（推断）' : ''}
            </span>
          )}
        </div>

        {/* Main split body */}
        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* Left selector */}
          <div
            className="flex w-1/2 flex-col border-r overflow-hidden"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            <div
              className="flex border-b p-2 gap-1"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              {(
                [
                  ['event', '按双语条目吸取（推荐）'],
                  ['styles', '按双 Style 吸取'],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  onClick={() => setTab(id)}
                  className="flex-1 rounded-md py-1.5 text-xs font-medium cursor-pointer transition"
                  style={{
                    backgroundColor: tab === id ? 'var(--accent-soft)' : 'transparent',
                    color: tab === id ? 'var(--accent)' : 'var(--text-secondary)',
                  }}
                >
                  {label}
                </button>
              ))}
            </div>

            {tab === 'event' ? (
              <div className="flex min-h-0 flex-1 flex-col p-2.5 gap-2">
                <div
                  className="flex items-center gap-1.5 rounded-md border px-2 py-1"
                  style={{ backgroundColor: 'var(--bg-input)', borderColor: 'var(--border-subtle)' }}
                >
                  <Search className="h-3.5 w-3.5 opacity-60" />
                  <input
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    placeholder="搜索对白文字或 Style..."
                    className="w-full bg-transparent text-xs outline-none"
                  />
                </div>
                <div className="flex-1 overflow-y-auto space-y-1 pr-0.5">
                  {loading && (
                    <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                      正在解析参考字幕...
                    </div>
                  )}
                  {filteredEvents.map((ev) => {
                    const active = selectedEventId === ev.id;
                    return (
                      <button
                        key={ev.id}
                        onClick={() => setSelectedEventId(ev.id)}
                        className="w-full rounded-lg border p-2 text-left text-xs transition cursor-pointer hover:border-amber-400/50"
                        style={{
                          backgroundColor: active ? 'var(--accent-soft)' : 'var(--bg-panel-elevated)',
                          borderColor: active ? 'rgba(245,158,11,0.45)' : 'var(--border-subtle)',
                        }}
                      >
                        <div className="flex items-center justify-between text-[10px]" style={{ color: 'var(--text-muted)' }}>
                          <span>
                            #{ev.id} · {ev.styleName} · {ev.startStr}
                          </span>
                          {ev.isBilingual && (
                            <span className="rounded bg-emerald-500/15 px-1 text-emerald-400">
                              双语
                            </span>
                          )}
                        </div>
                        <div className="mt-1 whitespace-pre-line text-[11px] leading-snug line-clamp-2">
                          {ev.visibleText}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            ) : (
              <div className="p-4 space-y-4 text-xs">
                <div className="space-y-1.5">
                  <label className="font-medium" style={{ color: 'var(--text-secondary)' }}>
                    中文样式 (ZH Style)
                  </label>
                  <select
                    value={zhStyle}
                    onChange={(e) => setZhStyle(e.target.value)}
                    className="w-full rounded-md border px-2.5 py-2 outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    {inspect?.styles.map((s) => (
                      <option key={s.name} value={s.name}>
                        {s.name} — {s.fontname} ({s.fontsize}pt)
                      </option>
                    ))}
                  </select>
                </div>
                <div className="space-y-1.5">
                  <label className="font-medium" style={{ color: 'var(--text-secondary)' }}>
                    英文样式 (EN Style)
                  </label>
                  <select
                    value={enStyle}
                    onChange={(e) => setEnStyle(e.target.value)}
                    className="w-full rounded-md border px-2.5 py-2 outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    {inspect?.styles.map((s) => (
                      <option key={s.name} value={s.name}>
                        {s.name} — {s.fontname} ({s.fontsize}pt)
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            )}
          </div>

          {/* Right result preview */}
          <div className="flex w-1/2 flex-col overflow-y-auto p-4 space-y-3">
            {error && (
              <div className="rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-400">
                {error}
              </div>
            )}

            {result && (
              <>
                <div
                  className="flex h-28 flex-col items-center justify-center rounded-xl border p-3 text-center"
                  style={{
                    background: 'linear-gradient(155deg,#0f172a,#1e293b)',
                    borderColor: 'rgba(255,255,255,0.1)',
                  }}
                >
                  <div
                    className="rounded px-3 py-1"
                    style={{
                      backgroundColor: result.preset.layout.backgroundBox.enabled
                        ? `rgba(0,0,0,${Math.min(0.85, result.preset.layout.backgroundBox.opacity)})`
                        : 'transparent',
                    }}
                  >
                    <div
                      style={{
                        color: result.preset.chinese.color,
                        fontWeight: result.preset.chinese.bold ? 700 : 400,
                        fontStyle: result.preset.chinese.italic ? 'italic' : 'normal',
                        fontSize: 18,
                      }}
                    >
                      参考样式预览字幕
                    </div>
                    <div
                      style={{
                        color: result.preset.english.color,
                        fontWeight: result.preset.english.bold ? 700 : 400,
                        fontStyle: result.preset.english.italic ? 'italic' : 'normal',
                        fontSize: 12,
                        opacity: result.preset.english.opacity,
                      }}
                    >
                      Extracted Reference Subtitle Preview
                    </div>
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-2 text-[11px]">
                  <div
                    className="rounded-lg border p-2.5 space-y-1"
                    style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="font-semibold">中文参数</div>
                    <div style={{ color: 'var(--text-secondary)' }}>字体：{result.preset.chinese.font}</div>
                    <div style={{ color: 'var(--text-secondary)' }}>字号：{result.preset.chinese.size.toFixed(1)}</div>
                    <div style={{ color: 'var(--text-secondary)' }}>
                      颜色：{result.preset.chinese.color} ({Math.round(result.preset.chinese.opacity * 100)}%)
                    </div>
                    <div style={{ color: 'var(--text-secondary)' }}>
                      描边：{result.preset.chinese.outlineWidth.toFixed(1)} · 阴影：{result.preset.chinese.shadowDepth.toFixed(1)}
                    </div>
                  </div>
                  <div
                    className="rounded-lg border p-2.5 space-y-1"
                    style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="font-semibold">英文参数</div>
                    <div style={{ color: 'var(--text-secondary)' }}>字体：{result.preset.english.font}</div>
                    <div style={{ color: 'var(--text-secondary)' }}>字号：{result.preset.english.size.toFixed(1)}</div>
                    <div style={{ color: 'var(--text-secondary)' }}>
                      颜色：{result.preset.english.color} ({Math.round(result.preset.english.opacity * 100)}%)
                    </div>
                    <div style={{ color: 'var(--text-secondary)' }}>
                      描边：{result.preset.english.outlineWidth.toFixed(1)} · 阴影：{result.preset.english.shadowDepth.toFixed(1)}
                    </div>
                  </div>
                </div>

                <div
                  className="rounded-lg border p-2.5 text-[11px]"
                  style={{ backgroundColor: 'var(--bg-input)', borderColor: 'var(--border-subtle)' }}
                >
                  画布：{result.preset.referenceCanvas.width}×{result.preset.referenceCanvas.height} ·
                  底部边距：{result.preset.layout.marginBottom} · 水平边距：{result.preset.layout.marginHorizontal} ·
                  背景框：{result.preset.layout.backgroundBox.enabled ? '开启 (BorderStyle=3)' : '关闭'}
                </div>

                {result.diagnostics.length > 0 && (
                  <div className="rounded-lg border border-amber-500/35 bg-amber-500/10 p-2.5 space-y-1 text-[11px] text-amber-300">
                    <div className="flex items-center gap-1.5 font-semibold">
                      <AlertTriangle className="h-3.5 w-3.5" />
                      以下特征无法通过静态预设完整复刻（已透明提示）
                    </div>
                    <ul className="list-disc pl-4 space-y-0.5 text-amber-200/90">
                      {result.diagnostics.map((d, i) => (
                        <li key={i}>{d.message}</li>
                      ))}
                    </ul>
                  </div>
                )}

                <div className="space-y-1">
                  <label className="text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                    预设名称
                  </label>
                  <input
                    value={presetName}
                    onChange={(e) => setPresetName(e.target.value)}
                    className="w-full rounded-md border px-2.5 py-1.5 text-xs outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  />
                </div>
              </>
            )}
          </div>
        </div>

        {/* Footer */}
        <div
          className="flex items-center justify-end gap-2 border-t px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}
        >
          <button
            onClick={onClose}
            className="rounded-lg border px-3 py-1.5 text-xs cursor-pointer"
            style={{ borderColor: 'var(--border-subtle)', color: 'var(--text-secondary)' }}
          >
            取消
          </button>
          <button
            disabled={!result}
            onClick={() => {
              if (!result) return;
              const finalPreset: PresetV2 = {
                ...result.preset,
                name: presetName.trim() || result.preset.name,
              };
              onApplyPreset(finalPreset);
              onClose();
            }}
            className="rounded-lg border px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-40"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            仅应用预览
          </button>
          <button
            disabled={!result}
            onClick={() => {
              if (!result) return;
              const name = presetName.trim() || result.preset.name;
              onApplyPreset({ ...result.preset, name }, name);
              onClose();
            }}
            className="flex items-center gap-1 rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 cursor-pointer hover:bg-amber-400 disabled:opacity-40"
          >
            <BookmarkPlus className="h-3.5 w-3.5" />
            应用并保存预设
          </button>
        </div>
      </div>
    </div>
  );
}
