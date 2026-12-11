import * as React from 'react';
import { Check, ChevronDown, X } from 'lucide-react';
import { cn } from '@/lib/utils';

export interface ComboboxOption {
  value: string;
  label: string;
  iconSrc?: string | null;
  badge?: string;
}

export interface ComboboxProps {
  options: ComboboxOption[];
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  emptyText?: string;
  className?: string;
}

export function Combobox({
  options,
  value,
  onChange,
  placeholder = 'Pick or type currency...',
  emptyText = 'No matching currency',
  className,
}: ComboboxProps) {
  const [open, setOpen] = React.useState(false);
  const [search, setSearch] = React.useState(value);
  const [activeIdx, setActiveIdx] = React.useState(0);
  const wrapRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    setSearch(value);
  }, [value]);

  React.useEffect(() => {
    const handleOutside = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, []);

  const filtered = React.useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return options.slice(0, 60);
    return options
      .filter(
        (o) =>
          o.label.toLowerCase().includes(q) ||
          o.value.toLowerCase().includes(q) ||
          (o.badge && o.badge.toLowerCase().includes(q)),
      )
      .slice(0, 60);
  }, [options, search]);

  const choose = (val: string) => {
    onChange(val);
    setSearch(val);
    setOpen(false);
  };

  return (
    <div ref={wrapRef} className={cn('relative w-full', className)}>
      <div className="relative flex items-center">
        <input
          type="text"
          value={search}
          placeholder={placeholder}
          onFocus={() => {
            setOpen(true);
            setActiveIdx(0);
          }}
          onChange={(e) => {
            const next = e.target.value;
            setSearch(next);
            onChange(next);
            setOpen(true);
            setActiveIdx(0);
          }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setOpen(true);
              setActiveIdx((i) => Math.min(filtered.length - 1, i + 1));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setActiveIdx((i) => Math.max(0, i - 1));
            } else if (e.key === 'Enter' && open && filtered[activeIdx]) {
              e.preventDefault();
              choose(filtered[activeIdx].value);
            } else if (e.key === 'Escape') {
              setOpen(false);
            }
          }}
          className="h-9 w-full rounded-[7px] border-[1.5px] border-[var(--obsidian-rim)] bg-[var(--obsidian-recess)] pl-3 pr-14 text-[13.5px] text-[var(--text-primary)] shadow-[inset_0_2px_6px_rgba(0,0,0,0.85)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent)]"
        />
        <div className="absolute right-2 flex items-center gap-1">
          {search && (
            <button
              type="button"
              aria-label="Clear filter"
              onClick={() => choose('')}
              className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            aria-label="Toggle currency list"
            onClick={() => setOpen((o) => !o)}
            className="p-0.5 text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <ChevronDown className="h-4 w-4" />
          </button>
        </div>
      </div>

      {open && (
        <div className="absolute left-0 right-0 top-[calc(100%+4px)] z-50 max-h-64 overflow-y-auto rounded-[8px] border-2 border-[var(--obsidian-edge)] bg-[var(--obsidian-mid)] p-1 shadow-[0_14px_30px_rgba(0,0,0,0.88)]">
          {filtered.length === 0 ? (
            <div className="px-3 py-2 text-xs text-[var(--text-muted)]">{emptyText}</div>
          ) : (
            filtered.map((opt, idx) => {
              const selected = opt.value === value;
              const highlighted = idx === activeIdx;
              return (
                <button
                  key={opt.value}
                  type="button"
                  onMouseEnter={() => setActiveIdx(idx)}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    choose(opt.value);
                  }}
                  className={cn(
                    'flex w-full items-center justify-between gap-2 rounded-[5px] px-2.5 py-1.5 text-left text-[13px] cursor-pointer',
                    highlighted
                      ? 'bg-[var(--obsidian-hover)] text-[var(--silver-bright)]'
                      : 'text-[var(--text-primary)]',
                  )}
                >
                  <span className="flex items-center gap-2 min-w-0">
                    {opt.iconSrc && (
                      <img
                        src={opt.iconSrc}
                        alt=""
                        className="h-4 w-4 shrink-0 rounded-sm object-contain"
                      />
                    )}
                    <span className="truncate">{opt.label}</span>
                  </span>
                  <span className="flex items-center gap-2 shrink-0">
                    {opt.badge && (
                      <span className="text-[11px] text-[var(--text-muted)]">{opt.badge}</span>
                    )}
                    {selected && <Check className="h-3.5 w-3.5 text-[var(--accent-bright)]" />}
                  </span>
                </button>
              );
            })
          )}
        </div>
      )}
    </div>
  );
}
