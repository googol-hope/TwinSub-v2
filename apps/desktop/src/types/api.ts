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
