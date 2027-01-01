import { useEffect, useMemo, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  CheckCircle2,
  FolderOpen,
  Layers,
  Square,
  X,
  XCircle,
} from 'lucide-react';
import {
  cancelBatchExport,
  onBatchFinished,
  onBatchProgress,
  startBatchExport,
} from '../lib/tauriApi';
import type {
  BatchExportReportDto,
  BatchFileStatus,
  BatchProgressEventDto,
  FileSummaryDto,
  PresetV2,
} from '../types/api';

interface BatchExportModalProps {
  files: FileSummaryDto[];
  preset: PresetV2;
  onClose: () => void;
}

type Phase = 'config' | 'running' | 'report';

export function BatchExportModal({ files, preset, onClose }: BatchExportModalProps) {
  const realFiles = files.filter((f) => !f.isDemo);
  const demoCount = files.length - realFiles.length;

  const [phase, setPhase] = useState<Phase>('config');
  const [mode, setMode] = useState<'same_dir' | 'output_dir'>('same_dir');
  const [outputDir, setOutputDir] = useState('');
  const [progress, setProgress] = useState<BatchProgressEventDto | null>(null);
  const [report, setReport] = useState<BatchExportReportDto | null>(null);
  const [filter, setFilter] = useState<'all' | BatchFileStatus>('all');
  const [stopping, setStopping] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && phase !== 'running') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, phase]);

  useEffect(() => {
    let unlistenP: (() => void) | undefined;
    let unlistenF: (() => void) | undefined;
    onBatchProgress((ev) => setProgress(ev)).then((fn) => (unlistenP = fn)).catch(() => {});
    onBatchFinished((rep) => {
      setReport(rep);
      setStopping(false);
      setPhase('report');
    })
      .then((fn) => (unlistenF = fn))
      .catch(() => {});
    return () => {
      unlistenP?.();
      unlistenF?.();
    };
  }, []);

  const pickOutputDir = async () => {
    const picked = await openDialog({ directory: true, multiple: false });
    if (typeof picked === 'string') {
      setOutputDir(picked);
      setMode('output_dir');
    }
  };

  const handleStart = async () => {
    if (mode === 'output_dir' && !outputDir.trim()) {
      setError('请选择输出文件夹');
      return;
    }
    setError(null);
    setProgress(null);
    setReport(null);
    setStopping(false);
    try {
      await startBatchExport({
        preset,
        outputMode:
          mode === 'same_dir'
            ? { kind: 'same_dir' }
            : { kind: 'output_dir', dir: outputDir },
        maxJobs: 4,
      });
      setPhase('running');
    } catch (e) {
      setError(String(e));
    }
  };

  const handleStop = async () => {
    setStopping(true);
    await cancelBatchExport().catch(() => {});
  };

  const filteredItems = useMemo(() => {
    if (!report) return [];
    if (filter === 'all') return report.items;
    return report.items.filter((i) => i.status === filter);
  }, [report, filter]);

  const pct =
    progress && progress.total > 0
      ? Math.min(100, Math.round((progress.completed / progress.total) * 100))
      : 0;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
      <div
        className="flex max-h-[82vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border shadow-2xl"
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
            <Layers className="h-4 w-4" style={{ color: 'var(--accent)' }} />
            <span className="text-sm font-semibold">流式并发批量导出</span>
          </div>
          <button
            onClick={onClose}
            disabled={phase === 'running'}
            className="rounded p-1 hover:bg-slate-500/15 disabled:opacity-30 cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4 space-y-4 text-xs">
          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-red-400">
              {error}
            </div>
          )}

          {phase === 'config' && (
            <>
              <div
                className="rounded-lg border p-3 space-y-1"
                style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
              >
                <div className="font-medium">
                  待导出：{realFiles.length} 份字幕文件
                  {demoCount > 0 && (
                    <span className="ml-2 text-[11px] font-normal" style={{ color: 'var(--text-muted)' }}>
                      （已自动排除 {demoCount} 份内置演示字幕）
                    </span>
                  )}
                </div>
                <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                  使用预设「{preset.name}」· 懒加载文件自动应用词边界智能对白范围 · 有界并发（≤4 线程）逐文件原子落盘不覆盖源文件
                </div>
              </div>

              <div className="space-y-2">
                <label
                  className="flex items-start gap-2.5 rounded-lg border p-3 cursor-pointer"
                  style={{
                    backgroundColor: mode === 'same_dir' ? 'var(--accent-soft)' : 'var(--bg-panel-elevated)',
                    borderColor: mode === 'same_dir' ? 'rgba(245,158,11,0.45)' : 'var(--border-subtle)',
                  }}
                >
                  <input
                    type="radio"
                    name="batchOutMode"
                    checked={mode === 'same_dir'}
                    onChange={() => setMode('same_dir')}
                    className="mt-0.5 accent-amber-500"
                  />
                  <div>
                    <div className="font-medium">导出到原文件同目录</div>
                    <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                      自动命名为 &lt;原文件名&gt;.twinsub.ass，同名冲突自动递增 .2.ass、.3.ass
                    </div>
                  </div>
                </label>

                <label
                  className="flex items-start gap-2.5 rounded-lg border p-3 cursor-pointer"
                  style={{
                    backgroundColor: mode === 'output_dir' ? 'var(--accent-soft)' : 'var(--bg-panel-elevated)',
                    borderColor: mode === 'output_dir' ? 'rgba(245,158,11,0.45)' : 'var(--border-subtle)',
                  }}
                >
                  <input
                    type="radio"
                    name="batchOutMode"
                    checked={mode === 'output_dir'}
                    onChange={() => setMode('output_dir')}
                    className="mt-0.5 accent-amber-500"
                  />
                  <div className="min-w-0 flex-1 space-y-2">
                    <div>
                      <div className="font-medium">统一输出到指定文件夹</div>
                      <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                        从文件夹拖入的文件将自动保留相对子目录结构
                      </div>
                    </div>
                    <div className="flex gap-1.5">
                      <input
                        value={outputDir}
                        onChange={(e) => {
                          setOutputDir(e.target.value);
                          setMode('output_dir');
                        }}
                        placeholder="选择或输入目标目录..."
                        className="min-w-0 flex-1 rounded-md border px-2 py-1 outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-primary)',
                        }}
                      />
                      <button
                        type="button"
                        onClick={pickOutputDir}
                        className="flex shrink-0 items-center gap-1 rounded-md border px-2.5 py-1 cursor-pointer hover:border-amber-400/50"
                        style={{ backgroundColor: 'var(--bg-panel)', borderColor: 'var(--border-subtle)' }}
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                        浏览
                      </button>
                    </div>
                  </div>
                </label>
              </div>
            </>
          )}

          {phase === 'running' && (
            <div className="space-y-4 py-4">
              <div className="flex items-center justify-between">
                <span className="font-medium">
                  {stopping ? '正在优雅停止（等待当前原子写入安全完成）...' : '正在流式批量转换...'}
                </span>
                <span className="font-semibold" style={{ color: 'var(--accent)' }}>
                  {progress?.completed ?? 0} / {progress?.total ?? realFiles.length} ({pct}%)
                </span>
              </div>
              <div className="h-2.5 w-full overflow-hidden rounded-full bg-slate-500/20">
                <div
                  className="h-full bg-amber-500 transition-all duration-150"
                  style={{ width: `${pct}%` }}
                />
              </div>
              <div className="truncate text-[11px]" style={{ color: 'var(--text-muted)' }}>
                最近处理：{progress?.currentFile || '准备中...'}
              </div>
              <div className="grid grid-cols-4 gap-2 text-center">
                {[
                  ['成功', progress?.succeeded ?? 0, 'text-emerald-400'],
                  ['需注意', progress?.withWarnings ?? 0, 'text-amber-400'],
                  ['失败', progress?.failed ?? 0, 'text-red-400'],
                  ['已取消', progress?.cancelled ?? 0, 'text-slate-400'],
                ].map(([label, val, color]) => (
                  <div
                    key={label as string}
                    className="rounded-lg border p-2"
                    style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                  >
                    <div className={`text-base font-bold ${color}`}>{val}</div>
                    <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                      {label}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {phase === 'report' && report && (
            <div className="space-y-3">
              <div className="grid grid-cols-4 gap-2 text-center">
                {[
                  ['成功', report.succeeded, 'text-emerald-400'],
                  ['需注意', report.withWarnings, 'text-amber-400'],
                  ['失败', report.failed, 'text-red-400'],
                  ['已取消', report.cancelled, 'text-slate-400'],
                ].map(([label, val, color]) => (
                  <div
                    key={label as string}
                    className="rounded-lg border p-2"
                    style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                  >
                    <div className={`text-base font-bold ${color}`}>{val}</div>
                    <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                      {label}
                    </div>
                  </div>
                ))}
              </div>

              <div className="flex items-center justify-between">
                <div className="flex gap-1">
                  {(
                    [
                      ['all', `全部 (${report.total})`],
                      ['warning', `需注意 (${report.withWarnings})`],
                      ['failed', `失败 (${report.failed})`],
                      ['cancelled', `已取消 (${report.cancelled})`],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      onClick={() => setFilter(id)}
                      className="rounded-md px-2 py-1 text-[11px] cursor-pointer transition"
                      style={{
                        backgroundColor: filter === id ? 'var(--accent-soft)' : 'var(--bg-input)',
                        color: filter === id ? 'var(--accent)' : 'var(--text-secondary)',
                      }}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                  耗时 {(report.elapsedMs / 1000).toFixed(2)}s
                </span>
              </div>

              <div className="max-h-64 overflow-y-auto space-y-1.5 pr-0.5">
                {filteredItems.map((item) => (
                  <div
                    key={item.fileId}
                    className="rounded-lg border p-2.5 space-y-1"
                    style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="flex items-center gap-2">
                      {item.status === 'ok' && <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-400" />}
                      {item.status === 'warning' && <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-400" />}
                      {item.status === 'failed' && <XCircle className="h-3.5 w-3.5 shrink-0 text-red-400" />}
                      {item.status === 'cancelled' && <Square className="h-3.5 w-3.5 shrink-0 text-slate-400" />}
                      <span className="truncate font-medium flex-1">{item.fileName}</span>
                      {(item.status === 'ok' || item.status === 'warning') && (
                        <span className="shrink-0 text-[10px]" style={{ color: 'var(--text-muted)' }}>
                          美化 {item.transformedEvents} · 保护 {item.protectedEvents}
                        </span>
                      )}
                    </div>
                    {item.outputPath && (
                      <div className="truncate text-[10px]" style={{ color: 'var(--text-muted)' }}>
                        → {item.outputPath}
                      </div>
                    )}
                    {item.error && (
                      <div className="text-[11px] text-red-400">{item.error}</div>
                    )}
                    {item.diagnostics.length > 0 && (
                      <details className="text-[10px]" style={{ color: 'var(--text-secondary)' }}>
                        <summary className="cursor-pointer opacity-80">
                          查看 {item.diagnostics.length} 条诊断信息
                        </summary>
                        <ul className="mt-1 list-disc pl-4 space-y-0.5">
                          {item.diagnostics.slice(0, 12).map((d, idx) => (
                            <li key={idx}>{d.message}</li>
                          ))}
                        </ul>
                      </details>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>

        {/* Footer */}
        <div
          className="flex items-center justify-end gap-2 border-t px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}
        >
          {phase === 'config' && (
            <>
              <button
                onClick={onClose}
                className="rounded-lg border px-3 py-1.5 text-xs cursor-pointer"
                style={{ borderColor: 'var(--border-subtle)', color: 'var(--text-secondary)' }}
              >
                取消
              </button>
              <button
                disabled={realFiles.length === 0}
                onClick={handleStart}
                className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 cursor-pointer hover:bg-amber-400 disabled:opacity-40"
              >
                开始导出 ({realFiles.length})
              </button>
            </>
          )}
          {phase === 'running' && (
            <button
              disabled={stopping}
              onClick={handleStop}
              className="flex items-center gap-1.5 rounded-lg bg-red-600 px-3.5 py-1.5 text-xs font-semibold text-white cursor-pointer hover:bg-red-500 disabled:opacity-50"
            >
              <Square className="h-3 w-3 fill-current" />
              {stopping ? '正在停止...' : '停止导出'}
            </button>
          )}
          {phase === 'report' && (
            <button
              onClick={onClose}
              className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 cursor-pointer hover:bg-amber-400"
            >
              完成
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
