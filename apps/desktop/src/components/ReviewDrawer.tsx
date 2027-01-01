import { useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpDown,
  EyeOff,
  Search,
  ShieldCheck,
  X,
} from 'lucide-react';
import type { EventSummaryDto } from '../types/api';
import type { FileScopeState } from '../store/useWorkspace';

interface ReviewDrawerProps {
  open: boolean;
  events: EventSummaryDto[];
  scope: FileScopeState;
  activeEventId: number;
  onSelectEvent: (id: number) => void;
  onUpdateScope: (updater: (prev: FileScopeState) => FileScopeState) => void;
  onClose: () => void;
}

type FilterKind = 'all' | 'needs_confirmation' | 'protected' | 'excluded';

export function ReviewDrawer({
  open,
  events,
  scope,
  activeEventId,
  onSelectEvent,
  onUpdateScope,
  onClose,
}: ReviewDrawerProps) {
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<FilterKind>('needs_confirmation');

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return events.filter((ev) => {
      const isExcluded = scope.excludedEvents.includes(ev.id);
      if (filter === 'needs_confirmation' && ev.status !== 'needs_confirmation') return false;
      if (filter === 'protected' && ev.status !== 'protected') return false;
      if (filter === 'excluded' && !isExcluded) return false;
      if (q && !ev.visibleText.toLowerCase().includes(q) && !ev.styleName.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [events, filter, query, scope.excludedEvents]);

  if (!open) return null;

  const toggleExclude = (id: number) => {
    onUpdateScope((prev) => {
      const exists = prev.excludedEvents.includes(id);
      return {
        ...prev,
        excludedEvents: exists
          ? prev.excludedEvents.filter((x) => x !== id)
          : [...prev.excludedEvents, id],
      };
    });
  };

  const cycleOrderOverride = (id: number) => {
    onUpdateScope((prev) => {
      const cur = prev.orderOverrides[id];
      const nextMap = { ...prev.orderOverrides };
      if (cur === undefined) nextMap[id] = true;
      else if (cur === true) nextMap[id] = false;
      else delete nextMap[id];
      return { ...prev, orderOverrides: nextMap };
    });
  };

  return (
    <div
      className="absolute inset-x-0 bottom-0 z-30 flex max-h-[58%] flex-col border-t shadow-2xl"
      style={{
        backgroundColor: 'var(--bg-panel)',
        borderColor: 'var(--border-strong)',
      }}
    >
      <div
        className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="flex items-center gap-2">
          <span className="text-xs font-semibold">条目核查与例外覆写</span>
          <div className="flex items-center gap-1 text-[11px]">
            {(
              [
                ['needs_confirmation', '需确认'],
                ['protected', '已保护'],
                ['excluded', '已排除'],
                ['all', '全部'],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                onClick={() => setFilter(k)}
                className="rounded-md px-2 py-0.5 transition cursor-pointer"
                style={{
                  backgroundColor: filter === k ? 'var(--accent-soft)' : 'transparent',
                  color: filter === k ? 'var(--accent)' : 'var(--text-secondary)',
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          <div
            className="flex items-center gap-1.5 rounded-md border px-2 py-1"
            style={{
              backgroundColor: 'var(--bg-input)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <Search className="h-3 w-3 opacity-50" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索台词或样式..."
              className="w-36 bg-transparent text-[11px] outline-none"
            />
          </div>
          <button
            onClick={onClose}
            className="rounded p-1 hover:bg-slate-500/15 cursor-pointer"
            title="收起抽屉"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-y-auto divide-y" style={{ borderColor: 'var(--border-subtle)' }}>
        {filtered.length === 0 ? (
          <div className="py-8 text-center text-xs" style={{ color: 'var(--text-muted)' }}>
            当前筛选下没有条目
          </div>
        ) : (
          filtered.map((ev) => {
            const isExcluded = scope.excludedEvents.includes(ev.id);
            const ov = scope.orderOverrides[ev.id];
            const isActive = ev.id === activeEventId;
            return (
              <div
                key={ev.id}
                onClick={() => onSelectEvent(ev.id)}
                className="flex items-center gap-3 px-4 py-2 text-xs cursor-pointer transition hover:bg-slate-500/5"
                style={{
                  backgroundColor: isActive ? 'var(--accent-soft)' : 'transparent',
                }}
              >
                <span className="w-9 shrink-0 font-mono text-[10px]" style={{ color: 'var(--text-muted)' }}>
                  #{ev.id}
                </span>
                <span className="w-24 shrink-0 font-mono text-[10px]" style={{ color: 'var(--text-secondary)' }}>
                  {ev.startStr}
                </span>
                <div className="min-w-0 flex-1">
                  <div className={`truncate ${isExcluded ? 'line-through opacity-50' : ''}`}>
                    {ev.visibleText.replace(/\n/g, '  /  ')}
                  </div>
                  <div className="mt-0.5 flex items-center gap-1.5 text-[10px]" style={{ color: 'var(--text-muted)' }}>
                    <span>{ev.styleName}</span>
                    {ev.status === 'needs_confirmation' && (
                      <span className="inline-flex items-center gap-0.5 text-amber-400">
                        <AlertTriangle className="h-2.5 w-2.5" /> 语种顺序需确认
                      </span>
                    )}
                    {ev.status === 'protected' && (
                      <span className="inline-flex items-center gap-0.5 text-emerald-400">
                        <ShieldCheck className="h-2.5 w-2.5" /> 特效原样保护
                      </span>
                    )}
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-1.5" onClick={(e) => e.stopPropagation()}>
                  {ev.status !== 'protected' && (
                    <button
                      onClick={() => cycleOrderOverride(ev.id)}
                      className="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[10px] transition cursor-pointer"
                      style={{
                        backgroundColor: ov !== undefined ? 'var(--accent-soft)' : 'var(--bg-input)',
                        borderColor: ov !== undefined ? 'rgba(245,158,11,0.4)' : 'var(--border-subtle)',
                        color: ov !== undefined ? 'var(--accent)' : 'var(--text-secondary)',
                      }}
                      title="点击切换：默认 → 中上英下 → 英上中下"
                    >
                      <ArrowUpDown className="h-2.5 w-2.5" />
                      {ov === true ? '中上' : ov === false ? '英上' : '默认'}
                    </button>
                  )}
                  <button
                    onClick={() => toggleExclude(ev.id)}
                    className="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[10px] transition cursor-pointer"
                    style={{
                      backgroundColor: isExcluded ? 'rgba(239,68,68,0.16)' : 'var(--bg-input)',
                      borderColor: isExcluded ? 'rgba(239,68,68,0.4)' : 'var(--border-subtle)',
                      color: isExcluded ? '#f87171' : 'var(--text-secondary)',
                    }}
                  >
                    <EyeOff className="h-2.5 w-2.5" />
                    {isExcluded ? '已排除' : '排除'}
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
