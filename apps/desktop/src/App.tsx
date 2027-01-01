import { useCallback, useEffect, useState } from 'react';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { BatchExportModal } from './components/BatchExportModal';
import { DualMergeModal } from './components/DualMergeModal';
import { LeftQueuePanel } from './components/LeftQueuePanel';
import { MkvTrackModal } from './components/MkvTrackModal';
import { PreviewStage } from './components/PreviewStage';
import { ReferenceExtractModal } from './components/ReferenceExtractModal';
import { RightPresetPanel } from './components/RightPresetPanel';
import { TopBar } from './components/TopBar';
import { classifyDroppedPaths, exportSingleAss } from './lib/tauriApi';
import { useWorkspace } from './store/useWorkspace';
import type { MergeSourceSpec, PresetV2 } from './types/api';

export default function App() {
  const ws = useWorkspace();
  const [exporting, setExporting] = useState(false);

  const [mkvModalPath, setMkvModalPath] = useState<string | null>(null);
  const [refModalOpen, setRefModalOpen] = useState(false);
  const [batchModalOpen, setBatchModalOpen] = useState(false);
  const [mergeModalState, setMergeModalState] = useState<{
    open: boolean;
    a: MergeSourceSpec | null;
    b: MergeSourceSpec | null;
  }>({ open: false, a: null, b: null });

  const [mergeSuggestion, setMergeSuggestion] = useState<{ a: string; b: string } | null>(null);

  const exportableCount = ws.files.filter((f) => !f.isDemo).length;

  // Global keyboard shortcuts: Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod) return;
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return;

      if (e.key.toLowerCase() === 'z' && !e.shiftKey) {
        e.preventDefault();
        ws.undo();
      } else if (e.key.toLowerCase() === 'y' || (e.key.toLowerCase() === 'z' && e.shiftKey)) {
        e.preventDefault();
        ws.redo();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [ws.undo, ws.redo]);

  // Tauri native drag-and-drop: mixed subtitles, folders, and MKV files
  useEffect(() => {
    if (!ws.isTauri) return;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'drop') {
          const rawPaths = event.payload.paths;
          if (rawPaths.length === 0) return;
          classifyDroppedPaths(rawPaths)
            .then(async (cls) => {
              if (cls.subtitleFiles.length > 0) {
                await ws.addFilesByPaths(cls.subtitleFiles);
                if (cls.subtitleFiles.length === 2) {
                  setMergeSuggestion({ a: cls.subtitleFiles[0], b: cls.subtitleFiles[1] });
                }
              }
              for (const folder of cls.folders) {
                const foundMkv = await ws.addFolderByPath(folder);
                if (foundMkv.length > 0) {
                  ws.showToast('info', `文件夹中另发现 ${foundMkv.length} 个 MKV 文件，可点「MKV」抽取`);
                }
              }
              if (cls.mkvFiles.length > 0) {
                setMkvModalPath(cls.mkvFiles[0]);
                if (cls.mkvFiles.length > 1) {
                  ws.showToast('info', `已打开首个 MKV（其余 ${cls.mkvFiles.length - 1} 个可稍后逐个抽取）`);
                }
              }
            })
            .catch((err) => ws.showToast('error', `拖入解析失败：${String(err)}`));
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, [ws.isTauri, ws.addFilesByPaths, ws.addFolderByPath, ws.showToast]);

  const handleOpenFiles = useCallback(async () => {
    if (!ws.isTauri) {
      ws.showToast('info', '请在 Tauri 桌面应用中打开本地字幕文件');
      return;
    }
    const selected = await openDialog({
      multiple: true,
      filters: [
        { name: '字幕与 MKV 容器', extensions: ['ass', 'ssa', 'srt', 'vtt', 'mkv'] },
      ],
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    const cls = await classifyDroppedPaths(paths);
    if (cls.subtitleFiles.length > 0) {
      await ws.addFilesByPaths(cls.subtitleFiles);
    }
    if (cls.mkvFiles.length > 0) {
      setMkvModalPath(cls.mkvFiles[0]);
    }
  }, [ws.isTauri, ws.showToast, ws.addFilesByPaths]);

  const handleOpenFolder = useCallback(async () => {
    if (!ws.isTauri) {
      ws.showToast('info', '请在 Tauri 桌面应用中选择文件夹');
      return;
    }
    const picked = await openDialog({ directory: true, multiple: false });
    if (typeof picked === 'string') {
      const mkvs = await ws.addFolderByPath(picked);
      if (mkvs.length > 0) {
        ws.showToast('info', `文件夹中另发现 ${mkvs.length} 个 MKV 文件，可点击左栏「MKV」抽取`);
      }
    }
  }, [ws.isTauri, ws.showToast, ws.addFolderByPath]);

  const handleOpenMkv = useCallback(async () => {
    if (!ws.isTauri) {
      ws.showToast('info', '请在 Tauri 桌面应用中选择 MKV 文件');
      return;
    }
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: 'Matroska 视频容器', extensions: ['mkv'] }],
    });
    if (typeof picked === 'string') {
      setMkvModalPath(picked);
    }
  }, [ws.isTauri, ws.showToast]);

  const handleOpenMerge = useCallback(() => {
    setMergeModalState({ open: true, a: null, b: null });
  }, []);

  const handleSelectQueueFile = useCallback(
    (id: string) => {
      ws.selectFile(id);
    },
    [ws.selectFile],
  );

  const handleUpdateMarginBottom = useCallback(
    (val: number, recordUndo: boolean) => {
      ws.updatePreset(
        (prev) => ({
          ...prev,
          layout: { ...prev.layout, marginBottom: val },
        }),
        recordUndo,
      );
    },
    [ws.updatePreset],
  );

  const handleToggleZoomFocus = useCallback(() => {
    ws.setZoomFocus((z) => !z);
  }, [ws.setZoomFocus]);

  const handleApplyTempFontOverride = useCallback(
    (orig: string, replacement: string) => {
      ws.setFontOverrides((prev) => ({ ...prev, [orig]: replacement }));
      ws.showToast('info', `已临时使用 ${replacement} 预览（导出仍保留原字体名 ${orig}）`);
    },
    [ws.setFontOverrides, ws.showToast],
  );

  const handleExport = async () => {
    if (!ws.activeFile) return;
    if (ws.activeFile.isDemo) {
      ws.showToast('info', '演示字幕仅用于预览体验，请先拖入您的真实字幕文件');
      return;
    }
    if (!ws.isTauri) return;
    setExporting(true);
    try {
      const stem = ws.activeFile.fileName.replace(/\.[^.]+$/, '');
      const target = await saveDialog({
        defaultPath: `${stem}.twinsub.ass`,
        filters: [{ name: 'ASS 字幕', extensions: ['ass'] }],
      });
      if (!target) {
        setExporting(false);
        return;
      }
      const res = await exportSingleAss({
        fileId: ws.activeFile.id,
        preset: ws.preset,
        outPath: target,
      });
      ws.showToast(
        'success',
        `已无损导出（${res.transformedEvents} 条已美化，${res.protectedEvents} 条受保护）→ ${res.outputPath}`,
      );
    } catch (e) {
      ws.showToast('error', `导出失败：${String(e)}`);
    } finally {
      setExporting(false);
    }
  };

  const handleApplyExtractedPreset = async (preset: PresetV2, saveAsName?: string) => {
    ws.setFontOverrides({});
    ws.updatePreset(preset, true);
    if (saveAsName) {
      try {
        await ws.handleSaveUserPreset(saveAsName);
      } catch (e) {
        ws.showToast('error', `保存预设失败：${String(e)}`);
      }
    } else {
      ws.showToast('success', `已吸取并应用参考样式「${preset.name}」`);
    }
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      <TopBar
        theme={ws.theme}
        onToggleTheme={() => ws.setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
        compareMode={ws.compareMode}
        onCompareModeChange={ws.setCompareMode}
        canUndo={ws.canUndo}
        canRedo={ws.canRedo}
        onUndo={ws.undo}
        onRedo={ws.redo}
        onOpenFiles={handleOpenFiles}
        onExport={handleExport}
        onOpenBatchExport={() => setBatchModalOpen(true)}
        exportableCount={exportableCount}
        exportDisabled={!ws.activeFile}
        exporting={exporting}
        isDemo={ws.activeFile?.isDemo ?? false}
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <LeftQueuePanel
          width={236}
          files={ws.files}
          activeFile={ws.activeFile}
          activeScope={ws.activeScope}
          onSelectFile={handleSelectQueueFile}
          onRemoveFile={ws.removeFile}
          onOpenFiles={handleOpenFiles}
          onOpenFolder={handleOpenFolder}
          onOpenMkv={handleOpenMkv}
          onOpenMerge={handleOpenMerge}
          scanning={ws.scanning}
          scanProgress={ws.scanProgress}
          onCancelScan={ws.handleCancelFolderScan}
          onUpdateScope={ws.updateActiveScope}
        />

        <PreviewStage
          isTauri={ws.isTauri}
          activeFile={ws.activeFile}
          activeScope={ws.activeScope}
          activeEventId={ws.activeEventId}
          onSelectEvent={ws.setActiveEventId}
          onUpdateScope={ws.updateActiveScope}
          preset={ws.effectivePreviewPreset}
          onUpdateMarginBottom={handleUpdateMarginBottom}
          backdropId={ws.backdropId}
          onBackdropChange={ws.setBackdropId}
          customBackdropUrl={ws.customBackdropUrl}
          onCustomBackdropChange={ws.setCustomBackdropUrl}
          compareMode={ws.compareMode}
          zoomFocus={ws.zoomFocus}
          onToggleZoomFocus={handleToggleZoomFocus}
          reviewOpen={ws.reviewOpen}
          onSetReviewOpen={ws.setReviewOpen}
          systemFonts={ws.systemFonts}
          onApplyTempFontOverride={handleApplyTempFontOverride}
          onRefreshFonts={ws.handleRefreshFonts}
        />

        <RightPresetPanel
          isTauri={ws.isTauri}
          builtinPresets={ws.builtinPresets}
          userPresets={ws.userPresets}
          activePreset={ws.preset}
          systemFonts={ws.systemFonts}
          onSelectPreset={(p) => {
            ws.setFontOverrides({});
            ws.updatePreset(p, true);
          }}
          onChangePreset={(updater) => ws.updatePreset(updater, true)}
          onSaveUserPreset={ws.handleSaveUserPreset}
          onDeleteUserPreset={ws.handleDeleteUserPreset}
          onOpenReferenceExtract={() => setRefModalOpen(true)}
          onNotify={ws.showToast}
        />
      </div>

      {/* Quick Merge Banner when dropping exactly 2 subtitle files */}
      {mergeSuggestion && (
        <div
          className="fixed bottom-16 right-6 z-40 flex items-center gap-2 rounded-lg border px-3 py-2 text-xs shadow-xl"
          style={{
            backgroundColor: 'var(--bg-panel-elevated)',
            borderColor: 'rgba(245,158,11,0.4)',
            color: 'var(--text-primary)',
          }}
        >
          <span>检测到同时拖入 2 份字幕，是否合并为双语轨？</span>
          <button
            onClick={() => {
              setMergeModalState({
                open: true,
                a: { kind: 'path', path: mergeSuggestion.a, encoding: null },
                b: { kind: 'path', path: mergeSuggestion.b, encoding: null },
              });
              setMergeSuggestion(null);
            }}
            className="rounded bg-amber-500 px-2 py-0.5 text-[11px] font-semibold text-slate-950 cursor-pointer"
          >
            一键合轨
          </button>
          <button
            onClick={() => setMergeSuggestion(null)}
            className="text-[11px] opacity-60 hover:opacity-100 cursor-pointer"
          >
            忽略
          </button>
        </div>
      )}

      {/* Global Toast */}
      {ws.toast && (
        <div
          className="fixed bottom-14 left-1/2 z-50 -translate-x-1/2 rounded-full border px-4 py-1.5 text-xs font-medium shadow-xl"
          style={{
            backgroundColor:
              ws.toast.kind === 'error'
                ? 'rgba(127, 29, 29, 0.96)'
                : ws.toast.kind === 'success'
                  ? 'rgba(6, 78, 59, 0.96)'
                  : 'rgba(15, 23, 42, 0.96)',
            borderColor: 'rgba(255,255,255,0.14)',
            color: '#f8fafc',
          }}
        >
          {ws.toast.text}
        </div>
      )}

      {/* M4 Modals */}
      {mkvModalPath && (
        <MkvTrackModal
          mkvPath={mkvModalPath}
          onClose={() => setMkvModalPath(null)}
          onNotify={ws.showToast}
          onExtracted={(added, openMergeWithPair) => {
            ws.appendWorkspaceFiles(added, true);
            if (openMergeWithPair && added.length === 2) {
              setMergeModalState({
                open: true,
                a: { kind: 'workspace_file', fileId: added[0].id },
                b: { kind: 'workspace_file', fileId: added[1].id },
              });
            }
          }}
        />
      )}

      {refModalOpen && (
        <ReferenceExtractModal
          workspaceFiles={ws.files}
          onClose={() => setRefModalOpen(false)}
          onApplyPreset={handleApplyExtractedPreset}
        />
      )}

      {mergeModalState.open && (
        <DualMergeModal
          workspaceFiles={ws.files}
          initialSourceA={mergeModalState.a}
          initialSourceB={mergeModalState.b}
          onClose={() => setMergeModalState({ open: false, a: null, b: null })}
          onMerged={(mergedFile) => {
            ws.appendWorkspaceFiles([mergedFile], true);
            ws.showToast('success', `已生成双语合轨「${mergedFile.fileName}」并载入预览`);
          }}
        />
      )}

      {batchModalOpen && (
        <BatchExportModal
          files={ws.files}
          preset={ws.preset}
          onClose={() => setBatchModalOpen(false)}
        />
      )}
    </div>
  );
}
