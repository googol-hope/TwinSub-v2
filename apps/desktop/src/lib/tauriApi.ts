import { invoke } from '@tauri-apps/api/core';
import type {
  AppPreferences,
  ExportResultDto,
  FileSummaryDto,
  InitWorkspaceResponse,
  OpenFilesResponse,
  ParsedPreviewFrame,
  PresetV2,
  PreviewFrameMeta,
  PreviewRenderRequest,
  StoredPresetEntry,
  TransformMode,
} from '../types/api';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function parseBinaryPreviewFrame(buffer: ArrayBuffer): ParsedPreviewFrame {
  const view = new DataView(buffer);
  const metaLen = view.getUint32(0, true);
  const metaBytes = new Uint8Array(buffer, 4, metaLen);
  const metaJson = new TextDecoder('utf-8').decode(metaBytes);
  const meta = JSON.parse(metaJson) as PreviewFrameMeta;
  const rgbaOffset = 4 + metaLen;
  const rgba = new Uint8ClampedArray(buffer, rgbaOffset, buffer.byteLength - rgbaOffset);
  return { meta, rgba };
}

export async function initWorkspace(): Promise<InitWorkspaceResponse> {
  return invoke<InitWorkspaceResponse>('init_workspace');
}

export async function openSubtitleFiles(paths: string[]): Promise<OpenFilesResponse> {
  return invoke<OpenFilesResponse>('open_subtitle_files', { paths });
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
  const buffer = await invoke<ArrayBuffer>('render_preview_frame', { request });
  return parseBinaryPreviewFrame(buffer);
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
