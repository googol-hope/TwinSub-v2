import { useState } from 'react';
import { Check, ChevronDown, ChevronRight } from 'lucide-react';
import { CINEMA_COLOR_SWATCHES } from '../lib/fontGroups';
import type { LanguageStyle, OutputMode, PresetV2 } from '../types/api';
import { FontPicker } from './FontPicker';

interface StyleInspectorProps {
  preset: PresetV2;
  systemFonts: string[];
  onChangePreset: (updater: (prev: PresetV2) => PresetV2) => void;
}

type TabId = 'chinese' | 'english' | 'layout';

function SliderNumberRow({
  label,
  value,
  min,
  max,
  step,
  suffix = '',
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  suffix?: string;
  onChange: (val: number) => void;
}) {
  return (
    <div className="space-y-1">
      <div className="flex items-center justify-between text-[11px]">
        <span style={{ color: 'var(--text-secondary)' }}>{label}</span>
        <div className="flex items-center gap-0.5">
          <input
            type="number"
            value={Number(value.toFixed(2))}
            min={min}
            max={max}
            step={step}
            onChange={(e) => {
              const n = parseFloat(e.target.value);
              if (!Number.isNaN(n)) onChange(Math.max(min, Math.min(max, n)));
            }}
            className="w-14 rounded border px-1.5 py-0.5 text-right font-mono text-[11px] outline-none"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          {suffix && (
            <span className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
              {suffix}
            </span>
          )}
        </div>
      </div>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(parseFloat(e.target.value))}
        className="studio-slider w-full"
      />
    </div>
  );
}

function ColorOpacityRow({
  label,
  color,
  opacity,
  onColorChange,
  onOpacityChange,
}: {
  label: string;
  color: string;
  opacity: number;
  onColorChange: (hex: string) => void;
  onOpacityChange: (op: number) => void;
}) {
  return (
    <div className="space-y-1.5 rounded-lg border p-2" style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
          {label}
        </span>
        <div className="flex items-center gap-1.5">
          <input
            type="color"
            value={color.slice(0, 7)}
            onChange={(e) => onColorChange(e.target.value.toUpperCase())}
            className="h-5 w-6 cursor-pointer rounded border-0 bg-transparent p-0"
          />
          <input
            type="text"
            value={color}
            onChange={(e) => {
              const v = e.target.value.trim();
              if (/^#[0-9a-fA-F]{0,6}$/.test(v)) onColorChange(v.toUpperCase());
            }}
            className="w-16 rounded border px-1.5 py-0.5 font-mono text-[10px] uppercase outline-none"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </div>
      </div>

      <div className="flex items-center gap-1">
        {CINEMA_COLOR_SWATCHES.map((sw) => (
          <button
            key={sw}
            type="button"
            onClick={() => onColorChange(sw)}
            className="relative h-4 w-4 rounded-full border border-white/20 transition hover:scale-110 cursor-pointer"
            style={{ backgroundColor: sw }}
            title={sw}
          >
            {color.toUpperCase() === sw && (
              <Check
                className="absolute inset-0 m-auto h-2.5 w-2.5"
                style={{ color: sw === '#000000' || sw === '#0B0D12' || sw === '#1E293B' ? '#fff' : '#000' }}
              />
            )}
          </button>
        ))}
      </div>

      <SliderNumberRow
        label="不透明度"
        value={Math.round(opacity * 100)}
        min={0}
        max={100}
        step={1}
        suffix="%"
        onChange={(pct) => onOpacityChange(pct / 100)}
      />
    </div>
  );
}

export function StyleInspector({ preset, systemFonts, onChangePreset }: StyleInspectorProps) {
  const [tab, setTab] = useState<TabId>('chinese');
  const [advOpen, setAdvOpen] = useState(false);

  const patchLang = (side: 'chinese' | 'english', patch: Partial<LanguageStyle>) => {
    onChangePreset((prev) => ({
      ...prev,
      [side]: { ...prev[side], ...patch },
    }));
  };

  const activeLang = tab === 'chinese' ? preset.chinese : preset.english;

  return (
    <div className="space-y-3">
      {/* Segmented Control */}
      <div
        className="grid grid-cols-3 rounded-lg border p-0.5 text-xs"
        style={{
          backgroundColor: 'var(--bg-input)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {(
          [
            ['chinese', '中文'],
            ['english', '英文'],
            ['layout', '布局'],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            onClick={() => setTab(id)}
            className="rounded-md py-1 font-medium transition cursor-pointer"
            style={
              tab === id
                ? {
                    backgroundColor: 'var(--bg-panel-elevated)',
                    color: 'var(--accent)',
                  }
                : { color: 'var(--text-secondary)' }
            }
          >
            {label}
          </button>
        ))}
      </div>

      {/* Chinese / English Style Tabs */}
      {(tab === 'chinese' || tab === 'english') && (
        <div className="space-y-3">
          <FontPicker
            label="字体"
            value={activeLang.font}
            fonts={systemFonts}
            onChange={(font) => patchLang(tab, { font })}
          />

          <div className="flex items-center gap-2">
            <button
              onClick={() => patchLang(tab, { bold: !activeLang.bold })}
              className="flex-1 rounded-lg border py-1.5 text-xs font-bold transition cursor-pointer"
              style={{
                backgroundColor: activeLang.bold ? 'var(--accent-soft)' : 'var(--bg-input)',
                borderColor: activeLang.bold ? 'var(--accent)' : 'var(--border-subtle)',
                color: activeLang.bold ? 'var(--accent)' : 'var(--text-secondary)',
              }}
            >
              B 粗体
            </button>
            <button
              onClick={() => patchLang(tab, { italic: !activeLang.italic })}
              className="flex-1 rounded-lg border py-1.5 text-xs italic transition cursor-pointer"
              style={{
                backgroundColor: activeLang.italic ? 'var(--accent-soft)' : 'var(--bg-input)',
                borderColor: activeLang.italic ? 'var(--accent)' : 'var(--border-subtle)',
                color: activeLang.italic ? 'var(--accent)' : 'var(--text-secondary)',
              }}
            >
              I 斜体
            </button>
          </div>

          <SliderNumberRow
            label="字号"
            value={activeLang.size}
            min={12}
            max={140}
            step={1}
            suffix="px"
            onChange={(size) => patchLang(tab, { size })}
          />

          <ColorOpacityRow
            label="文字颜色 & 不透明度"
            color={activeLang.color}
            opacity={activeLang.opacity}
            onColorChange={(color) => patchLang(tab, { color })}
            onOpacityChange={(opacity) => patchLang(tab, { opacity })}
          />

          <SliderNumberRow
            label="描边宽度"
            value={activeLang.outlineWidth}
            min={0}
            max={10}
            step={0.1}
            suffix="px"
            onChange={(outlineWidth) => patchLang(tab, { outlineWidth })}
          />

          <ColorOpacityRow
            label="描边颜色 & 不透明度"
            color={activeLang.outlineColor}
            opacity={activeLang.outlineOpacity}
            onColorChange={(outlineColor) => patchLang(tab, { outlineColor })}
            onOpacityChange={(outlineOpacity) => patchLang(tab, { outlineOpacity })}
          />

          <SliderNumberRow
            label="阴影深度"
            value={activeLang.shadowDepth}
            min={0}
            max={10}
            step={0.1}
            suffix="px"
            onChange={(shadowDepth) => patchLang(tab, { shadowDepth })}
          />

          <ColorOpacityRow
            label="阴影颜色 & 不透明度"
            color={activeLang.shadowColor}
            opacity={activeLang.shadowOpacity}
            onColorChange={(shadowColor) => patchLang(tab, { shadowColor })}
            onOpacityChange={(shadowOpacity) => patchLang(tab, { shadowOpacity })}
          />

          <SliderNumberRow
            label="字间距"
            value={activeLang.spacing}
            min={-4}
            max={12}
            step={0.1}
            suffix="px"
            onChange={(spacing) => patchLang(tab, { spacing })}
          />
        </div>
      )}

      {/* Layout Tab */}
      {tab === 'layout' && (
        <div className="space-y-3">
          <div className="grid grid-cols-2 gap-2">
            <button
              onClick={() =>
                onChangePreset((p) => ({
                  ...p,
                  layout: { ...p.layout, chineseFirst: true },
                }))
              }
              className="rounded-lg border py-1.5 text-xs font-medium cursor-pointer"
              style={{
                backgroundColor: preset.layout.chineseFirst ? 'var(--accent-soft)' : 'var(--bg-input)',
                borderColor: preset.layout.chineseFirst ? 'var(--accent)' : 'var(--border-subtle)',
                color: preset.layout.chineseFirst ? 'var(--accent)' : 'var(--text-secondary)',
              }}
            >
              中上 · 英下
            </button>
            <button
              onClick={() =>
                onChangePreset((p) => ({
                  ...p,
                  layout: { ...p.layout, chineseFirst: false },
                }))
              }
              className="rounded-lg border py-1.5 text-xs font-medium cursor-pointer"
              style={{
                backgroundColor: !preset.layout.chineseFirst ? 'var(--accent-soft)' : 'var(--bg-input)',
                borderColor: !preset.layout.chineseFirst ? 'var(--accent)' : 'var(--border-subtle)',
                color: !preset.layout.chineseFirst ? 'var(--accent)' : 'var(--text-secondary)',
              }}
            >
              英上 · 中下
            </button>
          </div>

          <SliderNumberRow
            label="底边距 (亦可直接拖动字幕)"
            value={preset.layout.marginBottom}
            min={0}
            max={300}
            step={1}
            suffix="px"
            onChange={(marginBottom) =>
              onChangePreset((p) => ({ ...p, layout: { ...p.layout, marginBottom } }))
            }
          />

          <SliderNumberRow
            label="水平安全边距"
            value={preset.layout.marginHorizontal}
            min={0}
            max={240}
            step={1}
            suffix="px"
            onChange={(marginHorizontal) =>
              onChangePreset((p) => ({ ...p, layout: { ...p.layout, marginHorizontal } }))
            }
          />

          {/* Background Box */}
          <div className="rounded-lg border p-2.5 space-y-2" style={{ borderColor: 'var(--border-subtle)', backgroundColor: 'var(--bg-panel-elevated)' }}>
            <label className="flex items-center justify-between cursor-pointer">
              <span className="text-xs font-medium">半透明背景框</span>
              <input
                type="checkbox"
                checked={preset.layout.backgroundBox.enabled}
                onChange={(e) =>
                  onChangePreset((p) => ({
                    ...p,
                    layout: {
                      ...p.layout,
                      backgroundBox: { ...p.layout.backgroundBox, enabled: e.target.checked },
                    },
                  }))
                }
                className="h-3.5 w-3.5 accent-amber-500"
              />
            </label>
            {preset.layout.backgroundBox.enabled && (
              <>
                <p className="text-[10px] leading-relaxed" style={{ color: 'var(--text-muted)' }}>
                  使用标准 ASS <code>BorderStyle=3</code>（全播放器兼容）：背景框复用描边通道，文字保持独立不透明度，描边自动关闭。
                </p>
                <ColorOpacityRow
                  label="框颜色 & 不透明度"
                  color={preset.layout.backgroundBox.color}
                  opacity={preset.layout.backgroundBox.opacity}
                  onColorChange={(color) =>
                    onChangePreset((p) => ({
                      ...p,
                      layout: { ...p.layout, backgroundBox: { ...p.layout.backgroundBox, color } },
                    }))
                  }
                  onOpacityChange={(opacity) =>
                    onChangePreset((p) => ({
                      ...p,
                      layout: { ...p.layout, backgroundBox: { ...p.layout.backgroundBox, opacity } },
                    }))
                  }
                />
                <SliderNumberRow
                  label="框内边距"
                  value={preset.layout.backgroundBox.padding}
                  min={0}
                  max={24}
                  step={0.5}
                  suffix="px"
                  onChange={(padding) =>
                    onChangePreset((p) => ({
                      ...p,
                      layout: { ...p.layout, backgroundBox: { ...p.layout.backgroundBox, padding } },
                    }))
                  }
                />
              </>
            )}
          </div>

          {/* Collapsible Advanced */}
          <div className="border-t pt-2" style={{ borderColor: 'var(--border-subtle)' }}>
            <button
              onClick={() => setAdvOpen((o) => !o)}
              className="flex w-full items-center justify-between text-[11px] font-medium cursor-pointer"
              style={{ color: 'var(--text-secondary)' }}
            >
              <span>高级布局选项</span>
              {advOpen ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
            </button>
            {advOpen && (
              <div className="mt-2 space-y-2.5">
                <SliderNumberRow
                  label="双语行距增量"
                  value={preset.layout.lineGap}
                  min={0}
                  max={40}
                  step={1}
                  suffix="px"
                  onChange={(lineGap) =>
                    onChangePreset((p) => ({ ...p, layout: { ...p.layout, lineGap } }))
                  }
                />
                <div>
                  <div className="mb-1 text-[11px]" style={{ color: 'var(--text-secondary)' }}>
                    ASS 输出模式
                  </div>
                  <select
                    value={preset.layout.outputMode}
                    onChange={(e) =>
                      onChangePreset((p) => ({
                        ...p,
                        layout: { ...p.layout, outputMode: e.target.value as OutputMode },
                      }))
                    }
                    className="w-full rounded-lg border px-2 py-1.5 text-xs outline-none"
                    style={{
                      backgroundColor: 'var(--bg-input)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    <option value="inline_single_event">单事件增量标签（最佳兼容性）</option>
                    <option value="dual_style_events">双 Style 分离事件（源码极简）</option>
                  </select>
                </div>
                <div className="text-[10px]" style={{ color: 'var(--text-muted)' }}>
                  参考画布：{preset.referenceCanvas.width} × {preset.referenceCanvas.height}（应用到不同分辨率时自动等比缩放）
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
