export type OutputMode = 'inline_single_event' | 'dual_style_events';
export type TransformMode = 'normal' | 'force';
export type BackdropId = 'midnight' | 'snow' | 'texture' | 'cinema' | 'custom';
export type CompareMode = 'after' | 'before' | 'split';
export type ThemeMode = 'dark' | 'light';

export interface ReferenceCanvas {
  width: number;
  height: number;
}

export interface BackgroundBoxConfig {
  enabled: boolean;
  color: string;
  opacity: number;
  padding: number;
}

export interface LayoutConfig {
  chineseFirst: boolean;
  alignment: number;
  marginBottom: number;
  marginHorizontal: number;
  lineGap: number;
  outputMode: OutputMode;
  backgroundBox: BackgroundBoxConfig;
}

export interface LanguageStyle {
  font: string;
  size: number;
  color: string;
  opacity: number;
  outlineColor: string;
  outlineOpacity: number;
  outlineWidth: number;
  shadowColor: string;
  shadowOpacity: number;
  shadowDepth: number;
  spacing: number;
  bold: boolean;
  italic: boolean;
}

export interface PresetV2 {
  version: number;
  id: string;
  name: string;
  referenceCanvas: ReferenceCanvas;
  layout: LayoutConfig;
  chinese: LanguageStyle;
  english: LanguageStyle;
}

export interface StoredPresetEntry {
  storageId: string;
  preset: PresetV2;
}

export interface PlayResInfo {
  rawX: number | null;
  rawY: number | null;
  effectiveX: number;
  effectiveY: number;
  wasInferred: boolean;
}

export interface StyleRecommendation {
  styleName: string;
  eventCount: number;
  dialogueCount: number;
  protectedCount: number;
  bilingualRatio: number;
  recommended: boolean;
  excludeReason: string | null;
}

export interface Diagnostic {
  severity: 'info' | 'warning' | 'error';
  code: string;
  scope: unknown;
  message: string;
}

export interface EventSummaryDto {
  id: number;
  styleName: string;
  startStr: string;
  endStr: string;
  startMs: number;
  endMs: number;
  midpointMs: number;
  visibleText: string;
  status: 'bilingual' | 'protected' | 'needs_confirmation' | 'single';
  excluded: boolean;
  orderOverride: boolean | null;
}

export interface FileSummaryDto {
  id: string;
  fileName: string;
  path: string | null;
  isDemo: boolean;
  loaded: boolean;
  fileSizeBytes: number;
  loadError: string | null;
  originLabel: string | null;
  sourceFormat: 'ass' | 'ssa' | 'srt' | 'web_vtt';
  encodingDetected: string;
  encodingOverride: string | null;
  playRes: PlayResInfo;
  totalEvents: number;
  protectedCount: number;
  needsConfirmationCount: number;
  styleRecommendations: StyleRecommendation[];
  selectedStyles: string[];
  mode: TransformMode;
  mergeDualEvents: boolean;
  events: EventSummaryDto[];
  diagnostics: Diagnostic[];
}

export interface AppPreferences {
  lastPresetId: string;
  theme: ThemeMode;
  backdropId: string;
}

export interface InitWorkspaceResponse {
  files: FileSummaryDto[];
  builtinPresets: PresetV2[];
  userPresets: StoredPresetEntry[];
  systemFonts: string[];
  preferences: AppPreferences;
}

export interface OpenFilesResponse {
  added: FileSummaryDto[];
  errors: string[];
}

export interface ClassifiedPathsDto {
  subtitleFiles: string[];
  folders: string[];
  mkvFiles: string[];
}

export interface ScanProgressEvent {
  scannedDirs: number;
  foundFiles: number;
  skippedEntries: number;
}

export interface ScanFolderResponse {
  added: FileSummaryDto[];
  mkvFiles: string[];
  diagnostics: Diagnostic[];
  cancelled: boolean;
}

export type MkvSubtitleCodec =
  | 'ass'
  | 'ssa'
  | 'srt'
  | 'web_vtt'
  | 'bitmap_unsupported'
  | 'other_unsupported';

export interface MkvSubtitleTrackInfo {
  trackNumber: number;
  codecId: string;
  codec: MkvSubtitleCodec;
  supported: boolean;
  unsupportedReason: string | null;
  language: string | null;
  name: string | null;
  isDefault: boolean;
  isForced: boolean;
}

export interface MkvProbeResult {
  fileName: string;
  fileSizeBytes: number;
  durationMs: number | null;
  tracks: MkvSubtitleTrackInfo[];
}

export interface MkvExtractProgressEvent {
  bytesRead: number;
  totalBytes: number;
  cuesExtracted: number;
}

export interface ExtractMkvResponse {
  added: FileSummaryDto[];
  errors: string[];
}

export interface ReferenceStyleInfoDto {
  name: string;
  fontname: string;
  fontsize: number;
  primaryColor: string;
  primaryOpacity: number;
  outlineColor: string;
  borderStyle: number;
  bold: boolean;
  italic: boolean;
}

export interface ReferenceEventCandidateDto {
  id: number;
  styleName: string;
  startStr: string;
  endStr: string;
  visibleText: string;
  isBilingual: boolean;
  isProtected: boolean;
}

export interface ReferenceAssInspectDto {
  sourceLabel: string;
  playRes: PlayResInfo;
  styles: ReferenceStyleInfoDto[];
  events: ReferenceEventCandidateDto[];
  diagnostics: Diagnostic[];
}

export type ReferenceExtractMode =
  | { mode: 'event'; eventId: number }
  | { mode: 'styles'; zhStyle: string; enStyle: string };

export interface ReferenceExtractRequest {
  path: string | null;
  fileId: string | null;
  encoding: string | null;
  nameOverride: string | null;
  target: ReferenceExtractMode;
}

export interface ReferenceExtractionResult {
  preset: PresetV2;
  diagnostics: Diagnostic[];
}

export type MergeSourceSpec =
  | { kind: 'path'; path: string; encoding: string | null }
  | { kind: 'workspace_file'; fileId: string };

export type MergeRoleHint = 'auto' | 'first_is_chinese' | 'second_is_chinese';

export interface DualMergeRequest {
  sourceA: MergeSourceSpec;
  sourceB: MergeSourceSpec;
  roleHint: MergeRoleHint;
}

export interface DualMergeCommitRequest extends DualMergeRequest {
  mergeDualEvents: boolean;
  outputName: string | null;
}

export interface MergePairSampleDto {
  startStr: string;
  endStr: string;
  zhText: string;
  enText: string;
  overlapRatio: number;
}

export interface DualMergePreviewDto {
  labelA: string;
  labelB: string;
  zhSourceLabel: string;
  enSourceLabel: string;
  pairedCount: number;
  partialOverlapCount: number;
  unpairedZhCount: number;
  unpairedEnCount: number;
  samplePairs: MergePairSampleDto[];
  diagnostics: Diagnostic[];
}

export type BatchOutputMode =
  | { kind: 'same_dir' }
  | { kind: 'output_dir'; dir: string };

export interface BatchExportRequest {
  preset: PresetV2;
  outputMode: BatchOutputMode;
  maxJobs: number | null;
}

export interface BatchStartResponse {
  total: number;
  excludedDemoCount: number;
}

export type BatchFileStatus = 'ok' | 'warning' | 'failed' | 'cancelled';

export interface BatchFileOutcomeDto {
  fileId: string;
  fileName: string;
  status: BatchFileStatus;
  outputPath: string | null;
  transformedEvents: number;
  protectedEvents: number;
  passthroughEvents: number;
  error: string | null;
  diagnostics: Diagnostic[];
}

export interface BatchProgressEventDto {
  total: number;
  completed: number;
  succeeded: number;
  withWarnings: number;
  failed: number;
  cancelled: number;
  currentFile: string;
}

export interface BatchExportReportDto {
  total: number;
  succeeded: number;
  withWarnings: number;
  failed: number;
  cancelled: number;
  elapsedMs: number;
  items: BatchFileOutcomeDto[];
}

export interface ExportResultDto {
  outputPath: string;
  transformedEvents: number;
  protectedEvents: number;
  passthroughEvents: number;
  diagnostics: Diagnostic[];
}

export interface PreviewFrameMeta {
  generation: number;
  variant: 'after' | 'before';
  canvasWidth: number;
  canvasHeight: number;
  dirtyX: number;
  dirtyY: number;
  dirtyWidth: number;
  dirtyHeight: number;
  activeCount: number;
  renderTimeUs: number;
  microAssBytes: number;
  missingFonts: string[];
  warnings: string[];
  recoveredFromCrash: boolean;
}

export interface ParsedPreviewFrame {
  meta: PreviewFrameMeta;
  rgba: Uint8ClampedArray;
}

export interface PreviewRenderRequest {
  generation: number;
  fileId: string;
  eventId: number;
  variant: 'after' | 'before';
  width: number;
  height: number;
  preset: PresetV2;
  selectedStyles: string[];
  excludedEvents: number[];
  orderOverrides: Record<number, boolean>;
  mode: TransformMode;
  refreshFonts: boolean;
}
