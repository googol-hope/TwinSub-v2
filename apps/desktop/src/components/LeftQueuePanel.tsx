import { memo, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Clock,
  Film,
  FileText,
  FolderPlus,
  Merge,
  ShieldCheck,
  Trash2,
  Upload,
  XCircle,
} from 'lucide-react';
import type { FileSummaryDto, ScanProgressEvent } from '../types/api';
import type { FileScopeState } from '../store/useWorkspace';

interface LeftQueuePanelProps {
  files: FileSummaryDto[];
  activeFile: FileSummaryDto | null;
  activeScope: FileScopeState;
  onSelectFile: (fileId: string) => void;
  onRemoveFile: (fileId: string) => void;
  onOpenFiles: () => void;
  onOpenFolder: () => void;
  onOpenMkv: () => void;
  onOpenMerge: () => void;
  scanning: boolean;
  scanProgress: ScanProgressEvent | null;
  onCancelScan: () => void;
  onUpdateScope: (updater: (prev: FileScopeState) => FileScopeState) => void;
  width: number;
}

export const LeftQueuePanel = memo(function LeftQueuePanel({
  files,
  activeFile,
  activeScope,
  onSelectFile,
  onRemoveFile,
  onOpenFiles,
  onOpenFolder,
  onOpenMkv,
  onOpenMerge,
  scanning,
  scanProgress,
  onCancelScan,
  onUpdateScope,
  width,
}: LeftQueuePanelProps) {
  const [advancedOpen, setAdvancedOpen] = useState(false);

  const toggleStyle = (styleName: string) => {
    onUpdateScope((prev) => {
      const exists = prev.selectedStyles.includes(styleName);
      const selectedStyles = exists
        ? prev.selectedStyles.filter((s) => s !== styleName)
        : [...prev.selectedStyles, styleName];
      return { ...prev, selectedStyles };
    });
  };

  const applyRecommended = () => {
    if (!activeFile) return;
    const rec = activeFile.styleRecommendations
      .filter((s) => s.recommended)
      .map((s) => s.styleName);
    onUpdateScope((prev) => ({ ...prev, selectedStyles: rec }));
  };

  const selectAllStyles = () => {
    if (!activeFile) return;
    onUpdateScope((prev) => ({
      ...prev,
      selectedStyles: activeFile.styleRecommendations.map((s) => s.styleName),
    }));
  };

  const clearStyles = () => {
    onUpdateScope((prev) => ({ ...prev, selectedStyles: [] }));
  };

  return (
    <aside
      className="flex shrink-0 flex-col border-r overflow-hidden"
      style={{
        width,
        backgroundColor: 'var(--bg-panel)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* Queue Header */}
      <div
        className="flex items-center justify-between px-3.5 py-2.5 border-b"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <span
          className="text-[11px] font-semibold uppercase tracking-wider"
          style={{ color: 'var(--text-secondary)' }}
        >
          字幕队列 ({files.length})
        </span>
        <button
          onClick={onOpenFiles}
          className="flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium transition hover:bg-slate-500/15 cursor-pointer"
          style={{ color: 'var(--accent)' }}
        >
          <Upload className="h-3 w-3" />
          添加
        </button>
      </div>

      {/* Quick Tool Row */}
      <div
        className="grid grid-cols-3 gap-1 border-b px-2 py-1.5"
        style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}
      >
        <button
          onClick={onOpenFolder}
          title="异步安全扫描整季文件夹"
          className="flex items-center justify-center gap-1 rounded border py-1 text-[10px] font-medium transition hover:border-amber-400/50 cursor-pointer"
          style={{ backgroundColor: 'var(--bg-panel)', borderColor: 'var(--border-subtle)', color: 'var(--text-secondary)' }}
        >
          <FolderPlus className="h-3 w-3" />
          文件夹
        </button>
        <button
          onClick={onOpenMkv}
          title="从 MKV 抽取内封字幕轨"
          className="flex items-center justify-center gap-1 rounded border py-1 text-[10px] font-medium transition hover:border-amber-400/50 cursor-pointer"
          style={{ backgroundColor: 'var(--bg-panel)', borderColor: 'var(--border-subtle)', color: 'var(--text-secondary)' }}
        >
          <Film className="h-3 w-3" />
          MKV
        </button>
        <button
          onClick={onOpenMerge}
          title="双文件合轨向导"
          className="flex items-center justify-center gap-1 rounded border py-1 text-[10px] font-medium transition hover:border-amber-400/50 cursor-pointer"
          style={{ backgroundColor: 'var(--bg-panel)', borderColor: 'var(--border-subtle)', color: 'var(--text-secondary)' }}
        >
          <Merge className="h-3 w-3" />
          合轨
        </button>
      </div>

      {/* Scanning Banner */}
      {scanning && (
        <div
          className="flex items-center justify-between gap-2 border-b px-3 py-1.5 text-[10px]"
          style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--accent-soft)' }}
        >
          <span className="truncate" style={{ color: 'var(--accent)' }}>
            扫描中：{scanProgress?.scannedDirs ?? 0} 目录 · {scanProgress?.foundFiles ?? 0} 文件
          </span>
          <button
            onClick={onCancelScan}
            className="shrink-0 rounded px-1.5 py-0.5 text-red-400 hover:bg-red-500/15 cursor-pointer"
          >
            停止
          </button>
        </div>
      )}

      {/* File List */}
      <div className="flex-1 overflow-y-auto p-2 space-y-1">
        {files.map((file) => {
          const active = file.id === activeFile?.id;
          return (
            <div
              key={file.id}
              onClick={() => onSelectFile(file.id)}
              className="group flex items-start gap-2 rounded-lg p-2 cursor-pointer transition border"
              style={{
                backgroundColor: active ? 'var(--accent-soft)' : 'transparent',
                borderColor: active ? 'rgba(245, 158, 11, 0.35)' : 'transparent',
                contentVisibility: 'auto',
                containIntrinsicSize: 'auto 56px',
              }}
            >
              <FileText
                className="mt-0.5 h-3.5 w-3.5 shrink-0"
                style={{ color: active ? 'var(--accent)' : 'var(--text-muted)' }}
              />
              <div className="min-w-0 flex-1">
                <div className="flex items-center justify-between gap-1">
                  <span className="truncate text-xs font-medium">{file.fileName}</span>
                  {!file.isDemo && (
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        onRemoveFile(file.id);
                      }}
                      className="opacity-0 group-hover:opacity-70 hover:!opacity-100 rounded p-0.5 cursor-pointer"
                      title="移出队列"
                    >
                      <Trash2 className="h-3 w-3" />
                    </button>
                  )}
                </div>
                <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[10px]">
                  {file.isDemo && (
                    <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-sky-400">演示</span>
                  )}
                  {!file.isDemo && file.originLabel && (
                    <span className="rounded bg-violet-500/15 px-1.5 py-0.5 text-violet-400">
                      {file.originLabel}
                    </span>
                  )}
                  <span
                    className="rounded px-1.5 py-0.5 uppercase"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      color: 'var(--text-muted)',
                    }}
                  >
                    {file.loaded
                      ? `${file.sourceFormat} · ${file.playRes.effectiveX}×${file.playRes.effectiveY}`
                      : file.sourceFormat}
                  </span>
                  {file.loadError ? (
                    <span className="inline-flex items-center gap-0.5 rounded bg-red-500/15 px-1.5 py-0.5 text-red-400">
                      <XCircle className="h-2.5 w-2.5" />
                      失败
                    </span>
                  ) : !file.loaded ? (
                    <span className="inline-flex items-center gap-0.5 rounded bg-slate-500/15 px-1.5 py-0.5 text-slate-400">
                      <Clock className="h-2.5 w-2.5" />
                      待加载
                    </span>
                  ) : file.needsConfirmationCount > 0 ? (
                    <span className="inline-flex items-center gap-0.5 rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-400">
                      <AlertTriangle className="h-2.5 w-2.5" />
                      {file.needsConfirmationCount}
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-0.5 rounded bg-emerald-500/15 px-1.5 py-0.5 text-emerald-400">
                      <CheckCircle2 className="h-2.5 w-2.5" />
                      就绪
                    </span>
                  )}
                </div>
              </div>
            </div>
          );
        })}

        <button
          onClick={onOpenFiles}
          className="mt-2 flex w-full flex-col items-center justify-center gap-1 rounded-lg border border-dashed py-4 text-[11px] transition hover:border-amber-400/60 cursor-pointer"
          style={{
            borderColor: 'var(--border-strong)',
            color: 'var(--text-muted)',
          }}
        >
          <Upload className="h-4 w-4 opacity-70" />
          拖入字幕 / 文件夹 / MKV
        </button>
      </div>

      {/* Smart Style Scope */}
      {activeFile && (
        <div
          className="border-t p-3 space-y-2.5"
          style={{
            borderColor: 'var(--border-subtle)',
            backgroundColor: 'var(--bg-panel-elevated)',
          }}
        >
          <div className="flex items-center justify-between">
            <span
              className="text-[11px] font-semibold uppercase tracking-wider"
              style={{ color: 'var(--text-secondary)' }}
            >
              智能对白范围
            </span>
            <span className="inline-flex items-center gap-1 text-[10px] text-emerald-400">
              <ShieldCheck className="h-3 w-3" />
              已保护 {activeFile.protectedCount} 条
            </span>
          </div>

          <div className="flex items-center gap-1 text-[10px]">
            <button
              onClick={applyRecommended}
              className="rounded px-2 py-0.5 transition hover:opacity-90 border cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-panel)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              推荐
            </button>
            <button
              onClick={selectAllStyles}
              className="rounded px-2 py-0.5 transition hover:opacity-90 border cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-panel)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              全选
            </button>
            <button
              onClick={clearStyles}
              className="rounded px-2 py-0.5 transition hover:opacity-90 border cursor-pointer"
              style={{
                backgroundColor: 'var(--bg-panel)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              清空
            </button>
          </div>

          <div className="max-h-40 overflow-y-auto space-y-1 pr-0.5">
            {activeFile.styleRecommendations.map((sr) => {
              const checked = activeScope.selectedStyles.includes(sr.styleName);
              return (
                <label
                  key={sr.styleName}
                  className="flex items-center gap-2 rounded-md px-2 py-1.5 text-xs cursor-pointer transition hover:bg-slate-500/10"
                  title={sr.excludeReason ?? undefined}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() => toggleStyle(sr.styleName)}
                    className="h-3.5 w-3.5 accent-amber-500 rounded"
                  />
                  <span className="min-w-0 flex-1 truncate">{sr.styleName}</span>
                  <span
                    className="shrink-0 text-[10px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {sr.dialogueCount}
                  </span>
                  {sr.excludeReason && (
                    <span className="shrink-0 rounded bg-slate-500/15 px-1 text-[9px] text-slate-400">
                      招牌/跳过
                    </span>
                  )}
                </label>
              );
            })}
          </div>

          {/* Collapsible Advanced Force Mode */}
          <div className="pt-1 border-t" style={{ borderColor: 'var(--border-subtle)' }}>
            <button
              onClick={() => setAdvancedOpen((o) => !o)}
              className="flex w-full items-center justify-between py-1 text-[11px] font-medium cursor-pointer"
              style={{ color: 'var(--text-secondary)' }}
            >
              <span>高级转换策略</span>
              {advancedOpen ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
            </button>
            {advancedOpen && (
              <div className="mt-1.5 space-y-1.5 rounded-md p-2 text-[11px]" style={{ backgroundColor: 'var(--bg-input)' }}>
                <label className="flex items-start gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={activeScope.mode === 'force'}
                    onChange={(e) =>
                      onUpdateScope((prev) => ({
                        ...prev,
                        mode: e.target.checked ? 'force' : 'normal',
                      }))
                    }
                    className="mt-0.5 h-3.5 w-3.5 accent-amber-500"
                  />
                  <div>
                    <div className="font-medium">强制统一模式</div>
                    <p className="mt-0.5 text-[10px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                      关闭时（默认普通模式）：保留原行内局部斜体/加粗强调，不覆盖预设粗斜体。开启后全部统一为预设样式。
                    </p>
                  </div>
                </label>
              </div>
            )}
          </div>
        </div>
      )}
    </aside>
  );
});
