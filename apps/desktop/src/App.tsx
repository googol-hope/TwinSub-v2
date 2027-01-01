import { useEffect, useState } from 'react';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { LeftQueuePanel } from './components/LeftQueuePanel';
import { PreviewStage } from './components/PreviewStage';
import { RightPresetPanel } from './components/RightPresetPanel';
import { TopBar } from './components/TopBar';
import { exportSingleAss } from './lib/tauriApi';
import { useWorkspace } from './store/useWorkspace';

export default function App() {
  const ws = useWorkspace();
  const [exporting, setExporting] = useState(false);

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

  // Tauri native drag-and-drop file listener
  useEffect(() => {
    if (!ws.isTauri) return;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'drop') {
          const paths = event.payload.paths.filter((p) =>
            /\.(ass|ssa|srt|vtt)$/i.test(p),
          );
          if (paths.length > 0) {
            ws.addFilesByPaths(paths);
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, [ws.isTauri, ws.addFilesByPaths]);

  const handleOpenFiles = async () => {
    if (!ws.isTauri) {
      ws.showToast('info', '请在 Tauri 桌面应用中打开本地字幕文件');
      return;
    }
    const selected = await openDialog({
      multiple: true,
      filters: [{ name: '字幕文件', extensions: ['ass', 'ssa', 'srt', 'vtt'] }],
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    await ws.addFilesByPaths(paths);
  };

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
        exportDisabled={!ws.activeFile}
        exporting={exporting}
        isDemo={ws.activeFile?.isDemo ?? false}
      />

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <LeftQueuePanel
          width={256}
          files={ws.files}
          activeFile={ws.activeFile}
          activeScope={ws.activeScope}
          onSelectFile={(id) => {
            ws.setActiveFileId(id);
            const target = ws.files.find((f) => f.id === id);
            ws.setActiveEventId(target?.events[0]?.id ?? 1);
          }}
          onRemoveFile={ws.removeFile}
          onOpenFiles={handleOpenFiles}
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
          onUpdateMarginBottom={(val, recordUndo) =>
            ws.updatePreset(
              (prev) => ({
                ...prev,
                layout: { ...prev.layout, marginBottom: val },
              }),
              recordUndo,
            )
          }
          backdropId={ws.backdropId}
          onBackdropChange={ws.setBackdropId}
          customBackdropUrl={ws.customBackdropUrl}
          onCustomBackdropChange={ws.setCustomBackdropUrl}
          compareMode={ws.compareMode}
          zoomFocus={ws.zoomFocus}
          onToggleZoomFocus={() => ws.setZoomFocus((z) => !z)}
          reviewOpen={ws.reviewOpen}
          onSetReviewOpen={ws.setReviewOpen}
          systemFonts={ws.systemFonts}
          onApplyTempFontOverride={(orig, replacement) => {
            ws.setFontOverrides((prev) => ({ ...prev, [orig]: replacement }));
            ws.showToast('info', `已临时使用 ${replacement} 预览（导出仍保留原字体名 ${orig}）`);
          }}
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
          onNotify={ws.showToast}
        />
      </div>

      {/* Global Toast */}
      {ws.toast && (
        <div
          className="fixed bottom-14 left-1/2 z-50 -translate-x-1/2 rounded-full border px-4 py-1.5 text-xs font-medium shadow-xl backdrop-blur-md"
          style={{
            backgroundColor:
              ws.toast.kind === 'error'
                ? 'rgba(127, 29, 29, 0.92)'
                : ws.toast.kind === 'success'
                  ? 'rgba(6, 78, 59, 0.92)'
                  : 'rgba(15, 23, 42, 0.92)',
            borderColor: 'rgba(255,255,255,0.14)',
            color: '#f8fafc',
          }}
        >
          {ws.toast.text}
        </div>
      )}
    </div>
  );
}
