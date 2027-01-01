import { useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { ArrowLeftRight, FolderOpen, Merge, X } from 'lucide-react';
import { commitDualFileMerge, previewDualFileMerge } from '../lib/tauriApi';
import type {
  DualMergePreviewDto,
  FileSummaryDto,
  MergeRoleHint,
  MergeSourceSpec,
} from '../types/api';

interface DualMergeModalProps {
  workspaceFiles: FileSummaryDto[];
  initialSourceA?: MergeSourceSpec | null;
  initialSourceB?: MergeSourceSpec | null;
  onClose: () => void;
  onMerged: (mergedFile: FileSummaryDto) => void;
}

function sourceLabel(spec: MergeSourceSpec | null, files: FileSummaryDto[]): string {
  if (!spec) return '未选择';
  if (spec.kind === 'path') {
    const parts = spec.path.split(/[/\\]/);
    return parts[parts.length - 1] || spec.path;
  }
  return files.find((f) => f.id === spec.fileId)?.fileName ?? '工作台文件';
}

export function DualMergeModal({
  workspaceFiles,
  initialSourceA = null,
  initialSourceB = null,
  onClose,
  onMerged,
}: DualMergeModalProps) {
  const realFiles = workspaceFiles.filter((f) => !f.isDemo);
  const [sourceA, setSourceA] = useState<MergeSourceSpec | null>(
    initialSourceA ?? (realFiles[0] ? { kind: 'workspace_file', fileId: realFiles[0].id } : null),
  );
  const [sourceB, setSourceB] = useState<MergeSourceSpec | null>(
    initialSourceB ?? (realFiles[1] ? { kind: 'workspace_file', fileId: realFiles[1].id } : null),
  );
  const [roleHint, setRoleHint] = useState<MergeRoleHint>('auto');
  const [mergeDualEvents, setMergeDualEvents] = useState(false);
  const [preview, setPreview] = useState<DualMergePreviewDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [committing, setCommitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  useEffect(() => {
    if (!sourceA || !sourceB) {
      setPreview(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    previewDualFileMerge({ sourceA, sourceB, roleHint })
      .then((res) => {
        if (!cancelled) {
          setPreview(res);
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setError(String(e));
          setPreview(null);
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [sourceA, sourceB, roleHint]);

  const pickFile = async (side: 'a' | 'b') => {
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: '字幕文件', extensions: ['ass', 'ssa', 'srt', 'vtt'] }],
    });
    if (typeof picked === 'string') {
      const spec: MergeSourceSpec = { kind: 'path', path: picked, encoding: null };
      if (side === 'a') setSourceA(spec);
      else setSourceB(spec);
    }
  };

  const handleSwapRoles = () => {
    setRoleHint((prev) => {
      if (prev === 'first_is_chinese') return 'second_is_chinese';
      if (prev === 'second_is_chinese') return 'first_is_chinese';
      return 'second_is_chinese';
    });
  };

  const handleCommit = async () => {
    if (!sourceA || !sourceB) return;
    setCommitting(true);
    setError(null);
    try {
      const merged = await commitDualFileMerge({
        sourceA,
        sourceB,
        roleHint,
        mergeDualEvents,
        outputName: null,
      });
      onMerged(merged);
      onClose();
    } catch (e) {
      setError(String(e));
      setCommitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs">
      <div
        className="flex max-h-[82vh] w-full max-w-3xl flex-col overflow-hidden rounded-xl border shadow-2xl"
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
            <Merge className="h-4 w-4" style={{ color: 'var(--accent)' }} />
            <span className="text-sm font-semibold">双文件确定性合轨向导</span>
          </div>
          <button onClick={onClose} className="rounded p-1 hover:bg-slate-500/15 cursor-pointer">
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Source pickers */}
        <div className="overflow-y-auto p-4 space-y-4">
          <div className="grid grid-cols-[1fr_auto_1fr] items-end gap-2">
            {(['a', 'b'] as const).map((side, idx) => {
              const spec = side === 'a' ? sourceA : sourceB;
              const setter = side === 'a' ? setSourceA : setSourceB;
              return (
                <>
                  {idx === 1 && (
                    <button
                      key="swap-btn"
                      onClick={handleSwapRoles}
                      title="互换中/英角色"
                      className="mb-0.5 rounded-lg border p-2 hover:border-amber-400/50 cursor-pointer"
                      style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                    >
                      <ArrowLeftRight className="h-4 w-4" />
                    </button>
                  )}
                  <div key={side} className="space-y-1.5">
                    <div className="flex items-center justify-between text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                      <span>文件 {side.toUpperCase()}</span>
                      {preview && (
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-400">
                          {preview.zhSourceLabel === sourceLabel(spec, workspaceFiles) ? '中文轨' : '英文轨'}
                        </span>
                      )}
                    </div>
                    <div className="flex gap-1.5">
                      <select
                        value={spec?.kind === 'workspace_file' ? spec.fileId : ''}
                        onChange={(e) => {
                          if (e.target.value) {
                            setter({ kind: 'workspace_file', fileId: e.target.value });
                          }
                        }}
                        className="min-w-0 flex-1 rounded-md border px-2 py-1.5 text-xs outline-none"
                        style={{
                          backgroundColor: 'var(--bg-input)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-primary)',
                        }}
                      >
                        <option value="">{spec?.kind === 'path' ? sourceLabel(spec, workspaceFiles) : '选择工作台字幕...'}</option>
                        {realFiles.map((f) => (
                          <option key={f.id} value={f.id}>
                            {f.fileName}
                          </option>
                        ))}
                      </select>
                      <button
                        onClick={() => pickFile(side)}
                        className="flex shrink-0 items-center gap-1 rounded-md border px-2 py-1.5 text-xs cursor-pointer hover:border-amber-400/50"
                        style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                        浏览
                      </button>
                    </div>
                  </div>
                </>
              );
            })}
          </div>

          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-400">
              {error}
            </div>
          )}

          {loading && (
            <div className="py-6 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
              正在按 150ms 容差 / ≥60% 重叠率计算配对...
            </div>
          )}

          {!loading && preview && (
            <>
              <div className="grid grid-cols-4 gap-2 text-center">
                {[
                  ['配对成功', preview.pairedCount, 'text-emerald-400'],
                  ['1-to-N 保持原轴', preview.partialOverlapCount, 'text-amber-400'],
                  ['孤立中文', preview.unpairedZhCount, 'text-sky-400'],
                  ['孤立英文', preview.unpairedEnCount, 'text-slate-300'],
                ].map(([label, val, color]) => (
                  <div
                    key={label as string}
                    className="rounded-lg border p-2.5"
                    style={{ backgroundColor: 'var(--bg-panel-elevated)', borderColor: 'var(--border-subtle)' }}
                  >
                    <div className={`text-lg font-bold ${color}`}>{val}</div>
                    <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                      {label}
                    </div>
                  </div>
                ))}
              </div>

              <div className="space-y-1.5">
                <div className="text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
                  配对抽样预览（前 {preview.samplePairs.length} 条）
                </div>
                <div
                  className="max-h-52 overflow-y-auto rounded-lg border divide-y text-xs"
                  style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-input)' }}
                >
                  {preview.samplePairs.length === 0 ? (
                    <div className="p-4 text-center text-[11px]" style={{ color: 'var(--text-muted)' }}>
                      未找到可配对时间轴，请检查两个文件是否匹配或点击互换角色。
                    </div>
                  ) : (
                    preview.samplePairs.map((pair, i) => (
                      <div key={i} className="p-2 space-y-0.5" style={{ borderColor: 'var(--border-subtle)' }}>
                        <div className="flex justify-between text-[10px]" style={{ color: 'var(--text-muted)' }}>
                          <span>
                            {pair.startStr} → {pair.endStr}
                          </span>
                          <span>重叠度 {Math.round(pair.overlapRatio * 100)}%</span>
                        </div>
                        <div className="truncate">{pair.zhText}</div>
                        <div className="truncate text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                          {pair.enText}
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>

              <label className="flex items-start gap-2 rounded-lg border p-2.5 text-xs cursor-pointer" style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}>
                <input
                  type="checkbox"
                  checked={mergeDualEvents}
                  onChange={(e) => setMergeDualEvents(e.target.checked)}
                  className="mt-0.5 h-3.5 w-3.5 accent-amber-500"
                />
                <div>
                  <div className="font-medium">合并配对条目为单事件双语（\N 分隔）</div>
                  <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                    默认关闭：保持 ZH / EN 双事件无损原轴；开启后合并为单条双语 Dialogue。
                  </div>
                </div>
              </label>
            </>
          )}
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
            disabled={!sourceA || !sourceB || !preview || committing}
            onClick={handleCommit}
            className="rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 cursor-pointer hover:bg-amber-400 disabled:opacity-40"
          >
            {committing ? '生成中...' : '载入工作台预览'}
          </button>
        </div>
      </div>
    </div>
  );
}
