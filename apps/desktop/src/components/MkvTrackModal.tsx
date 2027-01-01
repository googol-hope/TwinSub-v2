import { useEffect, useState } from 'react';
import { Film, Loader2, Merge, X } from 'lucide-react';
import { extractMkvToWorkspace, onMkvProgress, probeMkvFile } from '../lib/tauriApi';
import type { FileSummaryDto, MkvExtractProgressEvent, MkvProbeResult } from '../types/api';

interface MkvTrackModalProps {
  mkvPath: string;
  onClose: () => void;
  onExtracted: (files: FileSummaryDto[], openMergeWithPair?: boolean) => void;
  onNotify: (kind: 'info' | 'success' | 'error', text: string) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function MkvTrackModal({ mkvPath, onClose, onExtracted, onNotify }: MkvTrackModalProps) {
  const [probe, setProbe] = useState<MkvProbeResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<number[]>([]);
  const [extracting, setExtracting] = useState(false);
  const [progress, setProgress] = useState<MkvExtractProgressEvent | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !extracting) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, extracting]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    probeMkvFile(mkvPath)
      .then((res) => {
        if (cancelled) return;
        setProbe(res);
        const defaults = res.tracks.filter((t) => t.supported).map((t) => t.trackNumber);
        const pref = res.tracks.find((t) => t.supported && t.isDefault);
        setSelected(pref ? [pref.trackNumber] : defaults.slice(0, 1));
        setLoading(false);
      })
      .catch((e) => {
        if (cancelled) return;
        setError(String(e));
        setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [mkvPath]);

  useEffect(() => {
    if (!extracting) return;
    let unlisten: (() => void) | undefined;
    onMkvProgress((ev) => setProgress(ev))
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => unlisten?.();
  }, [extracting]);

  const toggleTrack = (num: number) => {
    setSelected((prev) =>
      prev.includes(num) ? prev.filter((n) => n !== num) : [...prev, num],
    );
  };

  const handleExtract = async (openMerge: boolean) => {
    if (selected.length === 0) return;
    setExtracting(true);
    setProgress(null);
    try {
      const res = await extractMkvToWorkspace(mkvPath, selected);
      if (res.added.length > 0) {
        onNotify('success', `已从 MKV 抽取 ${res.added.length} 条字幕轨`);
        onExtracted(res.added, openMerge && res.added.length === 2);
      }
      if (res.errors.length > 0) {
        onNotify('error', `部分轨道解析失败：${res.errors[0]}`);
      }
      onClose();
    } catch (e) {
      setError(`抽取失败：${String(e)}`);
      setExtracting(false);
    }
  };

  const pct =
    progress && progress.totalBytes > 0
      ? Math.min(100, Math.round((progress.bytesRead / progress.totalBytes) * 100))
      : 0;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
      <div
        className="flex w-full max-w-xl flex-col overflow-hidden rounded-xl border shadow-2xl"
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
          <div className="flex items-center gap-2 min-w-0">
            <Film className="h-4 w-4 shrink-0" style={{ color: 'var(--accent)' }} />
            <div className="min-w-0">
              <div className="text-sm font-semibold">MKV 内封字幕轨抽取</div>
              <div className="truncate text-[11px]" style={{ color: 'var(--text-muted)' }}>
                {probe ? `${probe.fileName} · ${formatBytes(probe.fileSizeBytes)}` : mkvPath}
              </div>
            </div>
          </div>
          <button
            onClick={onClose}
            disabled={extracting}
            className="rounded p-1 hover:bg-slate-500/15 disabled:opacity-30 cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="max-h-[55vh] overflow-y-auto p-4 space-y-2">
          {loading && (
            <div className="flex items-center justify-center gap-2 py-8 text-xs" style={{ color: 'var(--text-muted)' }}>
              <Loader2 className="h-4 w-4 animate-spin" />
              正在毫秒级探测 MKV 轨道信息（不扫描视频数据）...
            </div>
          )}

          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-400">
              {error}
            </div>
          )}

          {!loading && probe && probe.tracks.length === 0 && (
            <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
              该 MKV 文件内未检测到字幕轨道。
            </div>
          )}

          {!loading &&
            probe &&
            probe.tracks.map((t) => {
              const checked = selected.includes(t.trackNumber);
              return (
                <label
                  key={t.trackNumber}
                  className={`flex items-start gap-2.5 rounded-lg border p-2.5 text-xs transition ${
                    t.supported ? 'cursor-pointer hover:border-amber-400/50' : 'opacity-55 cursor-not-allowed'
                  }`}
                  style={{
                    backgroundColor: checked ? 'var(--accent-soft)' : 'var(--bg-panel-elevated)',
                    borderColor: checked ? 'rgba(245,158,11,0.45)' : 'var(--border-subtle)',
                  }}
                >
                  <input
                    type="checkbox"
                    disabled={!t.supported || extracting}
                    checked={checked}
                    onChange={() => toggleTrack(t.trackNumber)}
                    className="mt-0.5 h-3.5 w-3.5 accent-amber-500"
                  />
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-semibold">#{t.trackNumber}</span>
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px] font-medium uppercase"
                        style={{ backgroundColor: 'var(--bg-input)', color: 'var(--text-secondary)' }}
                      >
                        {t.codecId}
                      </span>
                      {t.language && (
                        <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] text-sky-400">
                          {t.language}
                        </span>
                      )}
                      {t.isDefault && (
                        <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] text-emerald-400">
                          默认
                        </span>
                      )}
                      {t.isForced && (
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-400">
                          强制
                        </span>
                      )}
                    </div>
                    {t.name && (
                      <div className="truncate text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                        {t.name}
                      </div>
                    )}
                    {t.unsupportedReason && (
                      <div className="text-[11px] text-amber-400">{t.unsupportedReason}</div>
                    )}
                  </div>
                </label>
              );
            })}

          {extracting && (
            <div className="mt-3 space-y-1.5 rounded-lg border p-3" style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-input)' }}>
              <div className="flex items-center justify-between text-[11px]">
                <span>正在单遍流式抽取字幕轨...</span>
                <span>
                  {pct}% · 已提取 {progress?.cuesExtracted ?? 0} 条
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-500/20">
                <div
                  className="h-full bg-amber-500 transition-all duration-150"
                  style={{ width: `${pct}%` }}
                />
              </div>
            </div>
          )}
        </div>

        {/* Footer */}
        <div
          className="flex items-center justify-between border-t px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}
        >
          <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            纯 Rust 本地抽取，零 FFmpeg 依赖
          </span>
          <div className="flex items-center gap-2">
            <button
              onClick={onClose}
              disabled={extracting}
              className="rounded-lg border px-3 py-1.5 text-xs cursor-pointer disabled:opacity-40"
              style={{ borderColor: 'var(--border-subtle)', color: 'var(--text-secondary)' }}
            >
              取消
            </button>
            {selected.length === 2 && (
              <button
                onClick={() => handleExtract(true)}
                disabled={extracting}
                className="flex items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-xs font-medium text-amber-400 cursor-pointer hover:bg-amber-500/25 disabled:opacity-40"
              >
                <Merge className="h-3.5 w-3.5" />
                抽取并进入合轨
              </button>
            )}
            <button
              onClick={() => handleExtract(false)}
              disabled={selected.length === 0 || extracting}
              className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 cursor-pointer hover:bg-amber-400 disabled:opacity-40"
            >
              {extracting ? '抽取中...' : `载入选中轨 (${selected.length})`}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
