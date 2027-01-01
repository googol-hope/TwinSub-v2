import { memo, useMemo, useState } from 'react';
import { ChevronDown, Search } from 'lucide-react';
import { isLikelyCjkFont } from '../lib/fontGroups';

interface FontPickerProps {
  value: string;
  fonts: string[];
  onChange: (font: string) => void;
  label?: string;
}

export const FontPicker = memo(function FontPicker({
  value,
  fonts,
  onChange,
  label,
}: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');

  const { cjkFonts, latinFonts } = useMemo(() => {
    if (!open) return { cjkFonts: [] as string[], latinFonts: [] as string[] };
    const q = query.trim().toLowerCase();
    const filtered = q ? fonts.filter((f) => f.toLowerCase().includes(q)) : fonts;
    const cjk: string[] = [];
    const latin: string[] = [];
    for (const f of filtered) {
      if (isLikelyCjkFont(f)) cjk.push(f);
      else latin.push(f);
    }
    return { cjkFonts: cjk.slice(0, 80), latinFonts: latin.slice(0, 120) };
  }, [open, fonts, query]);

  return (
    <div className="relative">
      {label && (
        <div className="mb-1 text-[11px] font-medium" style={{ color: 'var(--text-secondary)' }}>
          {label}
        </div>
      )}
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className="flex w-full items-center justify-between rounded-lg border px-2.5 py-1.5 text-xs transition hover:border-amber-400/50 cursor-pointer"
        style={{
          backgroundColor: 'var(--bg-input)',
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-primary)',
        }}
      >
        <span className="truncate" style={{ fontFamily: `"${value}", sans-serif` }}>
          {value}
        </span>
        <ChevronDown className="ml-2 h-3.5 w-3.5 shrink-0 opacity-60" />
      </button>

      {open && (
        <>
          <div className="fixed inset-0 z-30" onClick={() => setOpen(false)} />
          <div
            className="absolute left-0 right-0 z-40 mt-1 rounded-xl border shadow-2xl overflow-hidden"
            style={{
              backgroundColor: 'var(--bg-panel)',
              borderColor: 'var(--border-strong)',
            }}
          >
            <div className="flex items-center gap-1.5 border-b px-2.5 py-1.5" style={{ borderColor: 'var(--border-subtle)' }}>
              <Search className="h-3.5 w-3.5 opacity-50" />
              <input
                autoFocus
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="搜索本机字体..."
                className="w-full bg-transparent text-xs outline-none"
                style={{ color: 'var(--text-primary)' }}
              />
            </div>
            <div className="max-h-60 overflow-y-auto p-1">
              {cjkFonts.length > 0 && (
                <div className="mb-1">
                  <div className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: 'var(--text-muted)' }}>
                    中文字体 ({cjkFonts.length})
                  </div>
                  {cjkFonts.map((f) => (
                    <button
                      key={f}
                      type="button"
                      onClick={() => {
                        onChange(f);
                        setOpen(false);
                        setQuery('');
                      }}
                      className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-xs transition hover:bg-amber-500/15 cursor-pointer"
                      style={{
                        color: f === value ? 'var(--accent)' : 'var(--text-primary)',
                        fontFamily: `"${f}", sans-serif`,
                      }}
                    >
                      <span className="truncate">{f}</span>
                      <span className="ml-2 shrink-0 text-[10px] opacity-60">你好</span>
                    </button>
                  ))}
                </div>
              )}
              {latinFonts.length > 0 && (
                <div>
                  <div className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider" style={{ color: 'var(--text-muted)' }}>
                    西文字体 ({latinFonts.length})
                  </div>
                  {latinFonts.map((f) => (
                    <button
                      key={f}
                      type="button"
                      onClick={() => {
                        onChange(f);
                        setOpen(false);
                        setQuery('');
                      }}
                      className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-xs transition hover:bg-amber-500/15 cursor-pointer"
                      style={{
                        color: f === value ? 'var(--accent)' : 'var(--text-primary)',
                        fontFamily: `"${f}", sans-serif`,
                      }}
                    >
                      <span className="truncate">{f}</span>
                      <span className="ml-2 shrink-0 text-[10px] opacity-60">Abc</span>
                    </button>
                  ))}
                </div>
              )}
              {cjkFonts.length === 0 && latinFonts.length === 0 && (
                <div className="px-3 py-4 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
                  未找到匹配字体
                </div>
              )}
            </div>
          </div>
        </>
      )}
    </div>
  );
});
