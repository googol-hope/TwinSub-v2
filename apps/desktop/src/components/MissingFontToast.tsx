import { AlertCircle, RefreshCw, X } from 'lucide-react';
import { isLikelyCjkFont } from '../lib/fontGroups';

interface MissingFontToastProps {
  missingFonts: string[];
  systemFonts: string[];
  onApplyTempOverride: (originalFont: string, replacement: string) => void;
  onRefreshFonts: () => void;
  onDismiss: () => void;
}

export function MissingFontToast({
  missingFonts,
  systemFonts,
  onApplyTempOverride,
  onRefreshFonts,
  onDismiss,
}: MissingFontToastProps) {
  if (missingFonts.length === 0) return null;

  const pickFallback = (missing: string) => {
    const wantsCjk = isLikelyCjkFont(missing);
    const preferred = wantsCjk
      ? ['Microsoft YaHei', 'PingFang SC', 'Noto Sans CJK SC', 'SimHei']
      : ['Arial', 'Inter', 'Helvetica Neue', 'Segoe UI'];
    for (const p of preferred) {
      const hit = systemFonts.find((f) => f.toLowerCase() === p.toLowerCase());
      if (hit) return hit;
    }
    return systemFonts[0] ?? 'Arial';
  };

  return (
    <div
      className="absolute right-3 top-3 z-20 max-w-xs rounded-xl border p-3 shadow-xl backdrop-blur-md"
      style={{
        backgroundColor: 'rgba(19, 22, 29, 0.88)',
        borderColor: 'rgba(245, 158, 11, 0.4)',
        color: '#f8fafc',
      }}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-amber-300">
          <AlertCircle className="h-3.5 w-3.5 shrink-0" />
          检测到缺失字体 ({missingFonts.length})
        </div>
        <button onClick={onDismiss} className="opacity-60 hover:opacity-100 cursor-pointer">
          <X className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="mt-1.5 text-[11px] leading-relaxed text-slate-300">
        {missingFonts.join('、')}
      </div>
      <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
        <button
          onClick={() => {
            for (const m of missingFonts) {
              onApplyTempOverride(m, pickFallback(m));
            }
          }}
          className="rounded-md bg-amber-500 px-2 py-1 text-[10px] font-semibold text-slate-950 hover:bg-amber-400 cursor-pointer"
        >
          临时替换预览
        </button>
        <button
          onClick={onDismiss}
          className="rounded-md border border-white/15 px-2 py-1 text-[10px] text-slate-200 hover:bg-white/10 cursor-pointer"
        >
          保留原名导出
        </button>
        <button
          onClick={onRefreshFonts}
          className="inline-flex items-center gap-1 rounded-md border border-white/15 px-2 py-1 text-[10px] text-slate-200 hover:bg-white/10 cursor-pointer"
        >
          <RefreshCw className="h-2.5 w-2.5" />
          刷新字体
        </button>
      </div>
    </div>
  );
}
