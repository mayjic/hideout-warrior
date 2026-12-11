import * as React from 'react';
import { Check, ChevronsUpDown, X } from 'lucide-react';
import { cn } from '@/lib/utils';
import '@/components/ui/8bit/styles/retro.css';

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
  placeholder = 'Select currency...',
  emptyText = 'No currency found',
  className,
}: ComboboxProps) {
  const [open, setOpen] = React.useState(false);
  const [search, setSearch] = React.useState(value);
  const [highlightIdx, setHighlightIdx] = React.useState(0);
  const containerRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    setSearch(value);
  }, [value]);

  React.useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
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

  React.useEffect(() => {
    setHighlightIdx(0);
  }, [search, open]);

  const selectedOpt = React.useMemo(
    () => options.find((o) => o.value.toLowerCase() === value.trim().toLowerCase()),
    [options, value],
  );

  const commit = (val: string) => {
    onChange(val);
    setSearch(val);
    setOpen(false);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (!open) setOpen(true);
      setHighlightIdx((i) => Math.min(i + 1, Math.max(0, filtered.length - 1)));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setHighlightIdx((i) => Math.max(i - 1, 0));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (open && filtered[highlightIdx]) {
        commit(filtered[highlightIdx].value);
      } else {
        commit(search.trim());
      }
    } else if (e.key === 'Escape') {
      setOpen(false);
    }
  };

  return (
    <div ref={containerRef} className={cn('relative w-full', className)}>
      <div className="relative flex items-center bg-background border-y-4 border-foreground dark:border-ring">
        <div
          className="absolute inset-0 border-x-4 -mx-1 border-foreground dark:border-ring pointer-events-none"
          aria-hidden="true"
        />
        {selectedOpt?.iconSrc && (
          <img
            src={selectedOpt.iconSrc}
            alt=""
            className="ml-2.5 h-4 w-4 shrink-0 object-contain"
          />
        )}
        <input
          type="text"
          value={search}
          onFocus={() => setOpen(true)}
          onChange={(e) => {
            const next = e.target.value;
            setSearch(next);
            onChange(next);
            if (!open) setOpen(true);
          }}
          onKeyDown={handleKeyDown}
          placeholder={placeholder}
          className="retro w-full bg-transparent px-3 py-2 text-[10px] text-foreground placeholder:text-muted-foreground focus:outline-none"
        />
        {(search || value) && (
          <button
            type="button"
            title="Clear currency filter"
            onClick={() => {
              setSearch('');
              onChange('');
              setOpen(false);
            }}
            className="p-1.5 text-muted-foreground hover:text-foreground cursor-pointer z-10"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        )}
        <button
          type="button"
          title="Toggle currency list"
          onClick={() => setOpen((o) => !o)}
          className="p-1.5 pr-2 text-muted-foreground hover:text-foreground cursor-pointer z-10"
        >
          <ChevronsUpDown className="h-3.5 w-3.5" />
        </button>
      </div>

      {open && (
        <div className="retro absolute left-0 right-0 z-50 mt-2 max-h-72 overflow-y-auto bg-popover border-4 border-foreground dark:border-ring shadow-2xl">
          {filtered.length === 0 ? (
            <div className="px-3 py-3 text-[9px] text-muted-foreground">{emptyText}</div>
          ) : (
            filtered.map((opt, idx) => {
              const isSelected = opt.value.toLowerCase() === value.trim().toLowerCase();
              const isHi = idx === highlightIdx;
              return (
                <button
                  key={`${opt.value}-${idx}`}
                  type="button"
                  onMouseEnter={() => setHighlightIdx(idx)}
                  onClick={() => commit(opt.value)}
                  className={cn(
                    'flex w-full items-center justify-between gap-2 px-3 py-2.5 text-left text-[9px] transition-colors cursor-pointer border-b border-border/30 last:border-b-0',
                    isHi ? 'bg-accent text-accent-foreground' : 'text-popover-foreground hover:bg-muted',
                  )}
                >
                  <span className="flex items-center gap-2 min-w-0">
                    {opt.iconSrc ? (
                      <img
                        src={opt.iconSrc}
                        alt=""
                        className="h-4 w-4 shrink-0 object-contain"
                      />
                    ) : (
                      <span className="h-4 w-4 shrink-0 rounded-full border border-border inline-flex items-center justify-center text-[7px] text-primary">
                        {opt.label.slice(0, 1)}
                      </span>
                    )}
                    <span className="truncate">{opt.label}</span>
                  </span>
                  <span className="flex items-center gap-2 shrink-0">
                    {opt.badge && (
                      <span className="text-[8px] text-muted-foreground uppercase">
                        {opt.badge}
                      </span>
                    )}
                    {isSelected && <Check className="h-3.5 w-3.5 text-primary" />}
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
