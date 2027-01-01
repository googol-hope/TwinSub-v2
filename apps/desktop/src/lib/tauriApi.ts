import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AppPreferences,
  BatchExportReportDto,
  BatchExportRequest,
  BatchProgressEventDto,
  BatchStartResponse,
  ClassifiedPathsDto,
  DualMergeCommitRequest,
  DualMergePreviewDto,
  DualMergeRequest,
  ExportResultDto,
  ExtractMkvResponse,
  FileSummaryDto,
  InitWorkspaceResponse,
  MkvExtractProgressEvent,
  MkvProbeResult,
  OpenFilesResponse,
  ParsedPreviewFrame,
  PresetV2,
  PreviewFrameMeta,
  PreviewRenderRequest,
  ReferenceAssInspectDto,
  ReferenceExtractRequest,
  ReferenceExtractionResult,
  ScanFolderResponse,
  ScanProgressEvent,
  StoredPresetEntry,
  TransformMode,
} from '../types/api';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function parseBinaryPreviewFrame(
  input: ArrayBuffer | Uint8Array | number[],
): ParsedPreviewFrame {
  let bytes: Uint8Array;
  if (input instanceof ArrayBuffer) {
    bytes = new Uint8Array(input);
  } else if (input instanceof Uint8Array) {
    bytes = input;
  } else if (Array.isArray(input)) {
    bytes = new Uint8Array(input);
  } else {
    throw new TypeError(`Unexpected preview frame payload type: ${typeof input}`);
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const metaLen = view.getUint32(0, true);
  const metaBytes = bytes.subarray(4, 4 + metaLen);
  const metaJson = new TextDecoder('utf-8').decode(metaBytes);
  const meta = JSON.parse(metaJson) as PreviewFrameMeta;
  const rgba = new Uint8ClampedArray(
    bytes.buffer,
    bytes.byteOffset + 4 + metaLen,
    bytes.byteLength - (4 + metaLen),
  );
  return { meta, rgba };
}

export async function initWorkspace(): Promise<InitWorkspaceResponse> {
  return invoke<InitWorkspaceResponse>('init_workspace');
}

export async function classifyDroppedPaths(paths: string[]): Promise<ClassifiedPathsDto> {
  return invoke<ClassifiedPathsDto>('classify_dropped_paths', { paths });
}

export async function openSubtitleFiles(paths: string[]): Promise<OpenFilesResponse> {
  return invoke<OpenFilesResponse>('open_subtitle_files', { paths });
}

export async function selectAndLoadFile(fileId: string): Promise<FileSummaryDto> {
  return invoke<FileSummaryDto>('select_and_load_file', { fileId });
}

export async function scanFolderToQueue(
  folderPath: string,
  includeMkv = true,
): Promise<ScanFolderResponse> {
  return invoke<ScanFolderResponse>('scan_folder_to_queue', { folderPath, includeMkv });
}

export async function cancelFolderScan(): Promise<void> {
  return invoke<void>('cancel_folder_scan');
}

export async function probeMkvFile(path: string): Promise<MkvProbeResult> {
  return invoke<MkvProbeResult>('probe_mkv_file', { path });
}

export async function extractMkvToWorkspace(
  path: string,
  trackNumbers: number[],
): Promise<ExtractMkvResponse> {
  return invoke<ExtractMkvResponse>('extract_mkv_to_workspace', { path, trackNumbers });
}

export async function inspectReferenceAss(params: {
  path: string | null;
  fileId: string | null;
  encoding: string | null;
}): Promise<ReferenceAssInspectDto> {
  return invoke<ReferenceAssInspectDto>('inspect_reference_ass', params);
}

export async function extractPresetFromReference(
  request: ReferenceExtractRequest,
): Promise<ReferenceExtractionResult> {
  return invoke<ReferenceExtractionResult>('extract_preset_from_reference', { request });
}

export async function previewDualFileMerge(
  request: DualMergeRequest,
): Promise<DualMergePreviewDto> {
  return invoke<DualMergePreviewDto>('preview_dual_file_merge', { request });
}

export async function commitDualFileMerge(
  request: DualMergeCommitRequest,
): Promise<FileSummaryDto> {
  return invoke<FileSummaryDto>('commit_dual_file_merge', { request });
}

export async function startBatchExport(
  request: BatchExportRequest,
): Promise<BatchStartResponse> {
  return invoke<BatchStartResponse>('start_batch_export', { request });
}

export async function cancelBatchExport(): Promise<void> {
  return invoke<void>('cancel_batch_export');
}

export async function reloadFileEncoding(
  fileId: string,
  encoding: string | null,
): Promise<FileSummaryDto> {
  return invoke<FileSummaryDto>('reload_file_encoding', { fileId, encoding });
}

export async function removeFile(fileId: string): Promise<void> {
  return invoke<void>('remove_file', { fileId });
}

export async function updateFileScope(params: {
  fileId: string;
  selectedStyles: string[];
  excludedEvents: number[];
  orderOverrides: Record<number, boolean>;
  mode: TransformMode;
}): Promise<void> {
  return invoke<void>('update_file_scope', params);
}

export async function renderPreviewFrame(
  request: PreviewRenderRequest,
): Promise<ParsedPreviewFrame> {
  const payload = await invoke<ArrayBuffer | Uint8Array | number[]>('render_preview_frame', {
    request,
  });
  return parseBinaryPreviewFrame(payload);
}

export async function exportSingleAss(params: {
  fileId: string;
  preset: PresetV2;
  outPath: string | null;
}): Promise<ExportResultDto> {
  return invoke<ExportResultDto>('export_single_ass', params);
}

export async function refreshSystemFonts(): Promise<string[]> {
  return invoke<string[]>('refresh_system_fonts');
}

export async function saveUserPreset(
  storageId: string | null,
  preset: PresetV2,
): Promise<StoredPresetEntry> {
  return invoke<StoredPresetEntry>('save_user_preset', { storageId, preset });
}

export async function deleteUserPreset(storageId: string): Promise<void> {
  return invoke<void>('delete_user_preset', { storageId });
}

export async function importPresetText(
  text: string,
): Promise<{ preset: PresetV2; diagnostics: { message: string }[] }> {
  return invoke('import_preset_text', { text });
}

export async function encodePresetShareCode(preset: PresetV2): Promise<string> {
  return invoke<string>('encode_preset_share_code', { preset });
}

export async function savePreferences(prefs: AppPreferences): Promise<void> {
  return invoke<void>('save_preferences', { prefs });
}

export function onScanProgress(cb: (ev: ScanProgressEvent) => void): Promise<UnlistenFn> {
  return listen<ScanProgressEvent>('twinsub://scan-progress', (e) => cb(e.payload));
}

export function onMkvProgress(cb: (ev: MkvExtractProgressEvent) => void): Promise<UnlistenFn> {
  return listen<MkvExtractProgressEvent>('twinsub://mkv-progress', (e) => cb(e.payload));
}

export function onBatchProgress(cb: (ev: BatchProgressEventDto) => void): Promise<UnlistenFn> {
  return listen<BatchProgressEventDto>('twinsub://batch-export-progress', (e) => cb(e.payload));
}

export function onBatchFinished(cb: (ev: BatchExportReportDto) => void): Promise<UnlistenFn> {
  return listen<BatchExportReportDto>('twinsub://batch-export-finished', (e) => cb(e.payload));
}
