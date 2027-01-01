import { useState } from 'react';
import { BookmarkPlus, Copy, Import, Pipette, Trash2 } from 'lucide-react';
import { encodePresetShareCode, importPresetText } from '../lib/tauriApi';
import type { PresetV2, StoredPresetEntry } from '../types/api';
import { StyleInspector } from './StyleInspector';

interface RightPresetPanelProps {
  isTauri: boolean;
  builtinPresets: PresetV2[];
  userPresets: StoredPresetEntry[];
  activePreset: PresetV2;
  systemFonts: string[];
  onSelectPreset: (p: PresetV2) => void;
  onChangePreset: (updater: (prev: PresetV2) => PresetV2) => void;
  onSaveUserPreset: (name: string) => void;
  onDeleteUserPreset: (storageId: string) => void;
  onOpenReferenceExtract: () => void;
  onNotify: (kind: 'info' | 'success' | 'error', text: string) => void;
}

function PresetCard({
  preset,
  selected,
  onClick,
  onDelete,
}: {
  preset: PresetV2;
  selected: boolean;
  onClick: () => void;
  onDelete?: () => void;
}) {
  return (
    <div
      onClick={onClick}
      className="group relative flex flex-col overflow-hidden rounded-lg border p-2 text-left transition cursor-pointer hover:border-amber-400/60"
      style={{
        background: 'linear-gradient(155deg,#0f172a,#1e293b)',
        borderColor: selected ? 'var(--accent)' : 'rgba(255,255,255,0.1)',
        boxShadow: selected ? '0 0 0 1px rgba(245,158,11,0.5)' : 'none',
      }}
    >
      {onDelete && (
        <button
          onClick={(e) => {
            e.stopPropagation();
            onDelete();
          }}
          className="absolute right-1 top-1 hidden rounded bg-black/60 p-0.5 text-slate-300 hover:text-red-400 group-hover:block cursor-pointer"
          title="删除预设"
        >
          <Trash2 className="h-2.5 w-2.5" />
        </button>
      )}
      <div
        className="flex h-10 flex-col items-center justify-center rounded px-1 text-center leading-tight"
        style={{
          backgroundColor: preset.layout.backgroundBox.enabled
            ? `rgba(0,0,0,${Math.min(0.82, preset.layout.backgroundBox.opacity)})`
            : 'transparent',
        }}
      >
        <span
          className="text-[11px]"
          style={{
            color: preset.chinese.color,
            fontWeight: preset.chinese.bold ? 700 : 500,
            fontStyle: preset.chinese.italic ? 'italic' : 'normal',
            textShadow: preset.layout.backgroundBox.enabled
              ? 'none'
              : `0 1px 3px ${preset.chinese.outlineColor}`,
          }}
        >
          电影之夜
        </span>
        <span
          className="text-[8px]"
          style={{
            color: preset.english.color,
            fontWeight: preset.english.bold ? 700 : 400,
            fontStyle: preset.english.italic ? 'italic' : 'normal',
            opacity: preset.english.opacity,
          }}
        >
          Cinema Night
        </span>
      </div>
      <div className="mt-1 truncate text-[10px] font-medium text-slate-200">{preset.name}</div>
    </div>
  );
}

export function RightPresetPanel({
  isTauri,
  builtinPresets,
  userPresets,
  activePreset,
  systemFonts,
  onSelectPreset,
  onChangePreset,
  onSaveUserPreset,
  onDeleteUserPreset,
  onOpenReferenceExtract,
  onNotify,
}: RightPresetPanelProps) {
  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState('');
  const [saveName, setSaveName] = useState('');
  const [savingOpen, setSavingOpen] = useState(false);

  const handleCopyShareCode = async () => {
    try {
      const code = isTauri
        ? await encodePresetShareCode(activePreset)
        : `TWINSUB2:${btoa(unescape(encodeURIComponent(JSON.stringify(activePreset))))}`;
      await navigator.clipboard.writeText(code);
      onNotify('success', '已复制预设分享码到剪贴板');
    } catch (e) {
      onNotify('error', `复制失败：${String(e)}`);
    }
  };

  const handleImportSubmit = async () => {
    const trimmed = importText.trim();
    if (!trimmed) return;
    try {
      if (isTauri) {
        const res = await importPresetText(trimmed);
        onSelectPreset(res.preset);
        onNotify(
          'success',
          res.diagnostics.length > 0
            ? `已兼容迁移 v1 预设「${res.preset.name}」`
            : `已导入预设「${res.preset.name}」`,
        );
      } else {
        const parsed = JSON.parse(trimmed) as PresetV2;
        onSelectPreset(parsed);
        onNotify('success', `已导入预设「${parsed.name}」`);
      }
      setImportText('');
      setImportOpen(false);
    } catch (e) {
      onNotify('error', `导入失败：${String(e)}`);
    }
  };

  return (
    <aside
      className="flex w-[300px] shrink-0 flex-col border-l overflow-hidden"
      style={{
        backgroundColor: 'var(--bg-panel)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* Scrollable container */}
      <div className="flex-1 overflow-y-auto p-3.5 space-y-4">
        {/* Preset Gallery Header */}
        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span
              className="text-[11px] font-semibold uppercase tracking-wider"
              style={{ color: 'var(--text-secondary)' }}
            >
              影院级预设
            </span>
            <div className="flex items-center gap-1">
              <button
                onClick={onOpenReferenceExtract}
                title="从参考 ASS 吸取样式"
                className="rounded p-1 transition hover:bg-slate-500/15 cursor-pointer"
                style={{ color: 'var(--accent)' }}
              >
                <Pipette className="h-3.5 w-3.5" />
              </button>
              <button
                onClick={() => {
                  setSaveName(activePreset.name);
                  setSavingOpen((o) => !o);
                }}
                title="保存为个人预设"
                className="rounded p-1 transition hover:bg-slate-500/15 cursor-pointer"
                style={{ color: 'var(--text-secondary)' }}
              >
                <BookmarkPlus className="h-3.5 w-3.5" />
              </button>
              <button
                onClick={() => setImportOpen((o) => !o)}
                title="导入 v1/v2 JSON 或分享码"
                className="rounded p-1 transition hover:bg-slate-500/15 cursor-pointer"
                style={{ color: 'var(--text-secondary)' }}
              >
                <Import className="h-3.5 w-3.5" />
              </button>
              <button
                onClick={handleCopyShareCode}
                title="复制分享码"
                className="rounded p-1 transition hover:bg-slate-500/15 cursor-pointer"
                style={{ color: 'var(--text-secondary)' }}
              >
                <Copy className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          {savingOpen && (
            <div className="flex items-center gap-1.5 rounded-lg border p-1.5" style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-input)' }}>
              <input
                type="text"
                value={saveName}
                onChange={(e) => setSaveName(e.target.value)}
                placeholder="预设名称"
                className="min-w-0 flex-1 bg-transparent px-1 text-xs outline-none"
              />
              <button
                onClick={() => {
                  onSaveUserPreset(saveName);
                  setSavingOpen(false);
                }}
                className="rounded bg-amber-500 px-2 py-0.5 text-[11px] font-semibold text-slate-950 cursor-pointer"
              >
                保存
              </button>
            </div>
          )}

          {importOpen && (
            <div className="space-y-1.5 rounded-lg border p-2" style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-input)' }}>
              <textarea
                rows={3}
                value={importText}
                onChange={(e) => setImportText(e.target.value)}
                placeholder="粘贴 Preset v1/v2 JSON 或 TWINSUB2:... 分享码"
                className="w-full resize-none bg-transparent text-[11px] outline-none"
              />
              <div className="flex justify-end gap-1.5">
                <button
                  onClick={() => setImportOpen(false)}
                  className="rounded px-2 py-0.5 text-[10px] cursor-pointer"
                  style={{ color: 'var(--text-muted)' }}
                >
                  取消
                </button>
                <button
                  onClick={handleImportSubmit}
                  className="rounded bg-amber-500 px-2.5 py-0.5 text-[10px] font-semibold text-slate-950 cursor-pointer"
                >
                  导入并应用
                </button>
              </div>
            </div>
          )}

          <div className="grid grid-cols-2 gap-1.5">
            {builtinPresets.map((p) => (
              <PresetCard
                key={p.id}
                preset={p}
                selected={p.id === activePreset.id}
                onClick={() => onSelectPreset(p)}
              />
            ))}
          </div>

          {userPresets.length > 0 && (
            <div className="pt-2 space-y-1.5">
              <div className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: 'var(--text-muted)' }}>
                我的预设 ({userPresets.length})
              </div>
              <div className="grid grid-cols-2 gap-1.5">
                {userPresets.map((entry) => (
                  <PresetCard
                    key={entry.storageId}
                    preset={entry.preset}
                    selected={entry.preset.id === activePreset.id && entry.preset.name === activePreset.name}
                    onClick={() => onSelectPreset(entry.preset)}
                    onDelete={() => onDeleteUserPreset(entry.storageId)}
                  />
                ))}
              </div>
            </div>
          )}
        </div>

        <div className="h-px" style={{ backgroundColor: 'var(--border-subtle)' }} />

        {/* Style Inspector */}
        <StyleInspector
          preset={activePreset}
          systemFonts={systemFonts}
          onChangePreset={onChangePreset}
        />
      </div>
    </aside>
  );
}
