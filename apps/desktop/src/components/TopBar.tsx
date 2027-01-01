import {
  Download,
  FolderOpen,
  Layers,
  Moon,
  Redo2,
  Sparkles,
  Sun,
  Undo2,
} from 'lucide-react';
import type { CompareMode, ThemeMode } from '../types/api';

interface TopBarProps {
  theme: ThemeMode;
  onToggleTheme: () => void;
  compareMode: CompareMode;
  onCompareModeChange: (m: CompareMode) => void;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  onOpenFiles: () => void;
  onExport: () => void;
  onOpenBatchExport: () => void;
  exportableCount: number;
  exportDisabled: boolean;
  exporting: boolean;
  isDemo: boolean;
}

export function TopBar({
  theme,
  onToggleTheme,
  compareMode,
  onCompareModeChange,
  canUndo,
  canRedo,
  onUndo,
  onRedo,
  onOpenFiles,
  onExport,
  onOpenBatchExport,
  exportableCount,
  exportDisabled,
  exporting,
  isDemo,
}: TopBarProps) {
  return (
    <header
      className="flex h-13 shrink-0 items-center justify-between px-4 select-none border-b"
      style={{
        backgroundColor: 'var(--bg-panel)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* Left: Brand & Open */}
      <div className="flex items-center gap-3">
        <div className="flex items-center gap-2">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-amber-400 to-orange-500 text-slate-950 shadow-sm">
            <Sparkles className="h-4 w-4" />
          </div>
          <div className="flex items-baseline gap-1.5">
            <span className="text-sm font-semibold tracking-tight">TwinSub</span>
            <span
              className="rounded px-1.5 py-0.5 text-[10px] font-medium"
              style={{
                backgroundColor: 'var(--accent-soft)',
                color: 'var(--accent)',
              }}
            >
              v2
            </span>
          </div>
        </div>

        <div className="h-4 w-px bg-slate-500/20" />

        <button
          onClick={onOpenFiles}
          className="flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition hover:opacity-90 border cursor-pointer"
          style={{
            backgroundColor: 'var(--bg-panel-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          <FolderOpen className="h-3.5 w-3.5" />
          打开字幕
        </button>
      </div>

      {/* Center: Before / Split / After Segmented Switch */}
      <div
        className="flex items-center rounded-lg p-0.5 border"
        style={{
          backgroundColor: 'var(--bg-input)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {(
          [
            ['before', '原字幕'],
            ['split', '分屏对比'],
            ['after', '新样式'],
          ] as const
        ).map(([id, label]) => {
          const active = compareMode === id;
          return (
            <button
              key={id}
              onClick={() => onCompareModeChange(id)}
              className={`rounded-md px-3 py-1 text-xs font-medium transition cursor-pointer ${
                active ? 'shadow-sm' : 'opacity-65 hover:opacity-100'
              }`}
              style={
                active
                  ? {
                      backgroundColor: 'var(--bg-panel-elevated)',
                      color: 'var(--text-primary)',
                    }
                  : { color: 'var(--text-secondary)' }
              }
            >
              {label}
            </button>
          );
        })}
      </div>

      {/* Right: Undo/Redo, Theme, Export */}
      <div className="flex items-center gap-2">
        <div className="flex items-center gap-0.5">
          <button
            onClick={onUndo}
            disabled={!canUndo}
            title="撤销 (Ctrl+Z)"
            className="rounded-md p-1.5 transition disabled:opacity-30 hover:bg-slate-500/15 cursor-pointer disabled:cursor-default"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Undo2 className="h-4 w-4" />
          </button>
          <button
            onClick={onRedo}
            disabled={!canRedo}
            title="重做 (Ctrl+Y)"
            className="rounded-md p-1.5 transition disabled:opacity-30 hover:bg-slate-500/15 cursor-pointer disabled:cursor-default"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Redo2 className="h-4 w-4" />
          </button>
        </div>

        <button
          onClick={onToggleTheme}
          title={theme === 'dark' ? '切换浅色主题' : '切换深色主题'}
          className="rounded-md p-1.5 transition hover:bg-slate-500/15 cursor-pointer"
          style={{ color: 'var(--text-secondary)' }}
        >
          {theme === 'dark' ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
        </button>

        {exportableCount >= 2 && (
          <button
            onClick={onOpenBatchExport}
            title="流式并发批量导出队列中全部真实字幕"
            className="flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition hover:border-amber-400/50 cursor-pointer"
            style={{
              backgroundColor: 'var(--bg-panel-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            <Layers className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
            批量 ({exportableCount})
          </button>
        )}

        <button
          onClick={onExport}
          disabled={exportDisabled || exporting}
          title={isDemo ? '演示字幕仅用于预览，请先打开您的字幕文件' : '无损导出美化后的 ASS'}
          className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 shadow-sm transition hover:bg-amber-400 disabled:opacity-45 cursor-pointer disabled:cursor-not-allowed"
        >
          <Download className="h-3.5 w-3.5" />
          {exporting ? '导出中...' : '导出 ASS'}
        </button>
      </div>
    </header>
  );
}
