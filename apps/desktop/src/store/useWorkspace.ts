import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  cancelFolderScan,
  deleteUserPreset,
  initWorkspace,
  isTauriRuntime,
  onScanProgress,
  openSubtitleFiles,
  refreshSystemFonts,
  removeFile as apiRemoveFile,
  savePreferences,
  saveUserPreset,
  scanFolderToQueue,
  selectAndLoadFile,
  updateFileScope,
} from '../lib/tauriApi';
import type {
  BackdropId,
  CompareMode,
  FileSummaryDto,
  PresetV2,
  ScanProgressEvent,
  StoredPresetEntry,
  ThemeMode,
  TransformMode,
} from '../types/api';

const MAX_HISTORY = 80;

export const FALLBACK_PRESET: PresetV2 = {
  version: 2,
  id: 'netflix-cinema',
  name: 'Netflix 影院白',
  referenceCanvas: { width: 1920, height: 1080 },
  layout: {
    chineseFirst: true,
    alignment: 2,
    marginBottom: 52,
    marginHorizontal: 72,
    lineGap: 0,
    outputMode: 'inline_single_event',
    backgroundBox: { enabled: false, color: '#000000', opacity: 0.65, padding: 6 },
  },
  chinese: {
    font: 'Microsoft YaHei',
    size: 52,
    color: '#FFFFFF',
    opacity: 1,
    outlineColor: '#000000',
    outlineOpacity: 1,
    outlineWidth: 2.2,
    shadowColor: '#000000',
    shadowOpacity: 0.75,
    shadowDepth: 1.5,
    spacing: 0.5,
    bold: false,
    italic: false,
  },
  english: {
    font: 'Inter',
    size: 32,
    color: '#E8ECF2',
    opacity: 0.95,
    outlineColor: '#000000',
    outlineOpacity: 1,
    outlineWidth: 1.8,
    shadowColor: '#000000',
    shadowOpacity: 0.75,
    shadowDepth: 1.2,
    spacing: 0.2,
    bold: false,
    italic: false,
  },
};

export interface FileScopeState {
  selectedStyles: string[];
  excludedEvents: number[];
  orderOverrides: Record<number, boolean>;
  mode: TransformMode;
}

const EMPTY_SCOPE: FileScopeState = {
  selectedStyles: [],
  excludedEvents: [],
  orderOverrides: {},
  mode: 'normal',
};

export function useWorkspace() {
  const [ready, setReady] = useState(false);
  const [isTauri, setIsTauri] = useState(false);
  const [files, setFiles] = useState<FileSummaryDto[]>([]);
  const [activeFileId, setActiveFileId] = useState<string | null>(null);
  const [activeEventId, setActiveEventId] = useState<number>(1);
  const [scopes, setScopes] = useState<Record<string, FileScopeState>>({});

  const [builtinPresets, setBuiltinPresets] = useState<PresetV2[]>([FALLBACK_PRESET]);
  const [userPresets, setUserPresets] = useState<StoredPresetEntry[]>([]);
  const [preset, setPresetRaw] = useState<PresetV2>(FALLBACK_PRESET);
  const [systemFonts, setSystemFonts] = useState<string[]>([
    'Microsoft YaHei',
    'SimHei',
    'PingFang SC',
    'Arial',
    'Inter',
    'Helvetica Neue',
  ]);

  const [undoStack, setUndoStack] = useState<PresetV2[]>([]);
  const [redoStack, setRedoStack] = useState<PresetV2[]>([]);

  const [theme, setTheme] = useState<ThemeMode>('dark');
  const [backdropId, setBackdropId] = useState<BackdropId>('midnight');
  const [customBackdropUrl, setCustomBackdropUrl] = useState<string | null>(null);
  const [compareMode, setCompareMode] = useState<CompareMode>('after');
  const [zoomFocus, setZoomFocus] = useState(false);
  const [reviewOpen, setReviewOpen] = useState(false);
  const [fontOverrides, setFontOverrides] = useState<Record<string, string>>({});
  const [scanning, setScanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgressEvent | null>(null);
  const [toast, setToast] = useState<{ kind: 'info' | 'success' | 'error'; text: string } | null>(
    null,
  );

  const toastTimer = useRef<number | null>(null);
  const showToast = useCallback((kind: 'info' | 'success' | 'error', text: string) => {
    setToast({ kind, text });
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 4200);
  }, []);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
  }, [theme]);

  useEffect(() => {
    const tauri = isTauriRuntime();
    setIsTauri(tauri);
    if (!tauri) {
      setReady(true);
      return;
    }
    initWorkspace()
      .then((res) => {
        setFiles(res.files);
        setBuiltinPresets(res.builtinPresets);
        setUserPresets(res.userPresets);
        setSystemFonts(res.systemFonts);
        const initScopes: Record<string, FileScopeState> = {};
        for (const f of res.files) {
          initScopes[f.id] = {
            selectedStyles: f.selectedStyles,
            excludedEvents: f.events.filter((e) => e.excluded).map((e) => e.id),
            orderOverrides: Object.fromEntries(
              f.events.filter((e) => e.orderOverride !== null).map((e) => [e.id, e.orderOverride!]),
            ),
            mode: f.mode,
          };
        }
        setScopes(initScopes);
        if (res.files.length > 0) {
          setActiveFileId(res.files[0].id);
          setActiveEventId(res.files[0].events[0]?.id ?? 1);
        }
        const preferred =
          res.builtinPresets.find((p) => p.id === res.preferences.lastPresetId) ||
          res.userPresets.find((u) => u.preset.id === res.preferences.lastPresetId)?.preset ||
          res.builtinPresets[0];
        if (preferred) setPresetRaw(preferred);
        setTheme(res.preferences.theme === 'light' ? 'light' : 'dark');
        if (
          res.preferences.backdropId === 'midnight' ||
          res.preferences.backdropId === 'snow' ||
          res.preferences.backdropId === 'texture' ||
          res.preferences.backdropId === 'cinema'
        ) {
          setBackdropId(res.preferences.backdropId);
        }
        setReady(true);
      })
      .catch((err) => {
        showToast('error', `初始化失败：${String(err)}`);
        setReady(true);
      });
  }, [showToast]);

  // Persist lightweight preferences
  useEffect(() => {
    if (!ready || !isTauri) return;
    const id = window.setTimeout(() => {
      savePreferences({
        lastPresetId: preset.id,
        theme,
        backdropId: backdropId === 'custom' ? 'midnight' : backdropId,
      }).catch(() => {});
    }, 350);
    return () => window.clearTimeout(id);
  }, [ready, isTauri, preset.id, theme, backdropId]);

  const updatePreset = useCallback(
    (updater: PresetV2 | ((prev: PresetV2) => PresetV2), recordUndo = true) => {
      setPresetRaw((prev) => {
        const next = typeof updater === 'function' ? updater(prev) : updater;
        if (recordUndo) {
          setUndoStack((s) => [...s.slice(-(MAX_HISTORY - 1)), prev]);
          setRedoStack([]);
        }
        return next;
      });
    },
    [],
  );

  const undo = useCallback(() => {
    setUndoStack((prevStack) => {
      if (prevStack.length === 0) return prevStack;
      const last = prevStack[prevStack.length - 1];
      setPresetRaw((curr) => {
        setRedoStack((rs) => [...rs.slice(-(MAX_HISTORY - 1)), curr]);
        return last;
      });
      return prevStack.slice(0, -1);
    });
  }, []);

  const redo = useCallback(() => {
    setRedoStack((prevStack) => {
      if (prevStack.length === 0) return prevStack;
      const next = prevStack[prevStack.length - 1];
      setPresetRaw((curr) => {
        setUndoStack((us) => [...us.slice(-(MAX_HISTORY - 1)), curr]);
        return next;
      });
      return prevStack.slice(0, -1);
    });
  }, []);

  const activeFile = useMemo(
    () => files.find((f) => f.id === activeFileId) ?? null,
    [files, activeFileId],
  );
  const activeScope: FileScopeState = (activeFile && scopes[activeFile.id]) || EMPTY_SCOPE;

  const updateActiveScope = useCallback(
    (updater: (prev: FileScopeState) => FileScopeState) => {
      if (!activeFile) return;
      setScopes((all) => {
        const prev = all[activeFile.id] ?? {
          selectedStyles: activeFile.selectedStyles,
          excludedEvents: [],
          orderOverrides: {},
          mode: activeFile.mode,
        };
        const next = updater(prev);
        if (isTauri) {
          updateFileScope({
            fileId: activeFile.id,
            selectedStyles: next.selectedStyles,
            excludedEvents: next.excludedEvents,
            orderOverrides: next.orderOverrides,
            mode: next.mode,
          }).catch(() => {});
        }
        return { ...all, [activeFile.id]: next };
      });
    },
    [activeFile, isTauri],
  );

  const appendWorkspaceFiles = useCallback(
    (added: FileSummaryDto[], autoSelectFirst = true) => {
      if (added.length === 0) return;
      setFiles((prev) => [...prev, ...added]);
      setScopes((prev) => {
        const copy = { ...prev };
        for (const f of added) {
          copy[f.id] = {
            selectedStyles: f.selectedStyles,
            excludedEvents: f.events.filter((e) => e.excluded).map((e) => e.id),
            orderOverrides: Object.fromEntries(
              f.events.filter((e) => e.orderOverride !== null).map((e) => [e.id, e.orderOverride!]),
            ),
            mode: f.mode,
          };
        }
        return copy;
      });
      if (autoSelectFirst) {
        setActiveFileId(added[0].id);
        setActiveEventId(added[0].events[0]?.id ?? 1);
      }
    },
    [],
  );

  const selectFile = useCallback(
    async (fileId: string) => {
      setActiveFileId(fileId);
      const target = files.find((f) => f.id === fileId);
      if (!target) return;
      if (target.loaded) {
        setActiveEventId(target.events[0]?.id ?? 1);
        return;
      }
      if (!isTauri) return;
      try {
        const hydrated = await selectAndLoadFile(fileId);
        setFiles((prev) => prev.map((f) => (f.id === fileId ? hydrated : f)));
        setScopes((prev) => ({
          ...prev,
          [fileId]: prev[fileId]?.selectedStyles.length
            ? prev[fileId]
            : {
                selectedStyles: hydrated.selectedStyles,
                excludedEvents: [],
                orderOverrides: {},
                mode: hydrated.mode,
              },
        }));
        setActiveEventId(hydrated.events[0]?.id ?? 1);
      } catch (e) {
        setFiles((prev) =>
          prev.map((f) => (f.id === fileId ? { ...f, loadError: String(e) } : f)),
        );
        showToast('error', `载入失败：${String(e)}`);
      }
    },
    [files, isTauri, showToast],
  );

  const addFilesByPaths = useCallback(
    async (paths: string[]) => {
      if (!isTauri || paths.length === 0) return;
      try {
        const res = await openSubtitleFiles(paths);
        if (res.added.length > 0) {
          appendWorkspaceFiles(res.added, true);
          showToast('success', `已载入 ${res.added.length} 份字幕文件`);
        }
        if (res.errors.length > 0) {
          showToast('error', `部分文件读取失败：${res.errors[0]}`);
        }
      } catch (e) {
        showToast('error', `打开失败：${String(e)}`);
      }
    },
    [isTauri, appendWorkspaceFiles, showToast],
  );

  const addFolderByPath = useCallback(
    async (folderPath: string) => {
      if (!isTauri) return [];
      setScanning(true);
      setScanProgress({ scannedDirs: 0, foundFiles: 0, skippedEntries: 0 });
      let unlisten: (() => void) | undefined;
      try {
        unlisten = await onScanProgress((ev) => setScanProgress(ev));
      } catch {
        // ignore listener failure
      }
      try {
        const res = await scanFolderToQueue(folderPath, true);
        if (res.added.length > 0) {
          appendWorkspaceFiles(res.added, false);
          showToast(
            'success',
            res.cancelled
              ? `扫描已停止，已加入 ${res.added.length} 份字幕`
              : `已安全扫描并加入 ${res.added.length} 份字幕（按需懒加载）`,
          );
          if (activeFile?.isDemo && res.added[0]) {
            await selectFile(res.added[0].id);
          }
        } else if (res.mkvFiles.length === 0) {
          showToast('info', res.cancelled ? '扫描已取消' : '未在该文件夹中发现字幕文件');
        }
        return res.mkvFiles;
      } catch (e) {
        showToast('error', `扫描失败：${String(e)}`);
        return [];
      } finally {
        unlisten?.();
        setScanning(false);
        setScanProgress(null);
      }
    },
    [isTauri, appendWorkspaceFiles, activeFile?.isDemo, selectFile, showToast],
  );

  const handleCancelFolderScan = useCallback(async () => {
    if (!isTauri) return;
    await cancelFolderScan().catch(() => {});
  }, [isTauri]);

  const removeFile = useCallback(
    async (fileId: string) => {
      if (isTauri) {
        await apiRemoveFile(fileId).catch(() => {});
      }
      setFiles((prev) => {
        const next = prev.filter((f) => f.id !== fileId);
        if (activeFileId === fileId) {
          setActiveFileId(next[0]?.id ?? null);
          setActiveEventId(next[0]?.events[0]?.id ?? 1);
        }
        return next;
      });
    },
    [activeFileId, isTauri],
  );

  const handleRefreshFonts = useCallback(async () => {
    if (!isTauri) return;
    try {
      const fonts = await refreshSystemFonts();
      setSystemFonts(fonts);
      showToast('success', `已刷新系统字体（共 ${fonts.length} 个字体族）`);
    } catch (e) {
      showToast('error', `刷新字体失败：${String(e)}`);
    }
  }, [isTauri, showToast]);

  const handleSaveUserPreset = useCallback(
    async (name: string) => {
      if (!isTauri) return;
      const toSave: PresetV2 = { ...preset, name: name.trim() || preset.name };
      const saved = await saveUserPreset(null, toSave);
      setUserPresets((prev) => [...prev.filter((p) => p.storageId !== saved.storageId), saved]);
      showToast('success', `已保存个人预设「${saved.preset.name}」`);
    },
    [isTauri, preset, showToast],
  );

  const handleDeleteUserPreset = useCallback(
    async (storageId: string) => {
      if (!isTauri) return;
      await deleteUserPreset(storageId);
      setUserPresets((prev) => prev.filter((p) => p.storageId !== storageId));
      showToast('info', '已删除个人预设');
    },
    [isTauri, showToast],
  );

  // Build effective preset applying temporary missing-font overrides for preview only.
  // Preserve reference identity when no override applies so PreviewStage avoids redundant renders.
  const effectivePreviewPreset: PresetV2 = useMemo(() => {
    const zhOverride = fontOverrides[preset.chinese.font];
    const enOverride = fontOverrides[preset.english.font];
    if (!zhOverride && !enOverride) return preset;
    return {
      ...preset,
      chinese: zhOverride ? { ...preset.chinese, font: zhOverride } : preset.chinese,
      english: enOverride ? { ...preset.english, font: enOverride } : preset.english,
    };
  }, [preset, fontOverrides]);

  return {
    ready,
    isTauri,
    files,
    setFiles,
    activeFile,
    activeFileId,
    setActiveFileId,
    activeEventId,
    setActiveEventId,
    activeScope,
    updateActiveScope,
    builtinPresets,
    userPresets,
    preset,
    effectivePreviewPreset,
    updatePreset,
    systemFonts,
    canUndo: undoStack.length > 0,
    canRedo: redoStack.length > 0,
    undo,
    redo,
    theme,
    setTheme,
    backdropId,
    setBackdropId,
    customBackdropUrl,
    setCustomBackdropUrl,
    compareMode,
    setCompareMode,
    zoomFocus,
    setZoomFocus,
    reviewOpen,
    setReviewOpen,
    fontOverrides,
    setFontOverrides,
    toast,
    showToast,
    scanning,
    scanProgress,
    handleCancelFolderScan,
    selectFile,
    appendWorkspaceFiles,
    addFilesByPaths,
    addFolderByPath,
    removeFile,
    handleRefreshFonts,
    handleSaveUserPreset,
    handleDeleteUserPreset,
  };
}
