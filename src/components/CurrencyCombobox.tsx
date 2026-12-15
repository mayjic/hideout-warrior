import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, Search } from 'lucide-react';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { formatNumber } from '@/lib/format';
import type { CurrencyCatalogItem } from '@/types';

export interface CurrencyComboboxProps {
  catalog: CurrencyCatalogItem[];
  value: CurrencyCatalogItem | null;
  onChange: (item: CurrencyCatalogItem) => void;
  placeholder?: string;
  className?: string;
}

export function CurrencyCombobox({
  catalog,
  value,
  onChange,
  placeholder = 'Select PoE 2 currency...',
  className = '',
}: CurrencyComboboxProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    function handleOutside(e: MouseEvent) {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    }
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return catalog.slice(0, 50);
    return catalog
      .filter(
        (item) =>
          item.displayName.toLowerCase().includes(q) ||
          item.assetId.toLowerCase().includes(q)
      )
      .slice(0, 50);
  }, [catalog, query]);

  return (
    <div ref={rootRef} className={`relative ${className}`}>
      <button
        type="button"
        onClick={() => {
          setOpen((v) => !v);
          window.setTimeout(() => inputRef.current?.focus(), 0);
        }}
        className="flex h-9 w-full items-center justify-between gap-2 rounded-[8px] border border-[#27272a] bg-[#141417] px-3 text-left text-[12.5px] text-[#fafafa] transition-colors hover:border-[#3f3f46] focus:border-[#d4af37]/60 focus:outline-none cursor-pointer"
      >
        <div className="flex min-w-0 items-center gap-2">
          {value ? (
            <>
              <CurrencyIcon
                assetId={value.assetId}
                displayName={value.displayName}
                iconUrl={value.iconUrl}
                size="sm"
              />
              <span className="truncate font-medium">{value.displayName}</span>
              {value.priceEx > 0 && (
                <span className="mono text-[11px] text-[#71717a]">
                  ~{formatNumber(value.priceEx, 2)} ex
                </span>
              )}
            </>
          ) : (
            <span className="truncate text-[#71717a]">{placeholder}</span>
          )}
        </div>
        <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[#71717a]" />
      </button>

      {open && (
        <div className="absolute left-0 top-full z-50 mt-1.5 w-full min-w-[260px] rounded-[10px] border border-[#27272a] bg-[#111113] p-1.5 shadow-2xl">
          <div className="mb-1.5 flex items-center gap-2 rounded-[7px] border border-[#27272a] bg-[#09090b] px-2.5 py-1.5">
            <Search className="h-3.5 w-3.5 shrink-0 text-[#71717a]" />
            <input
              ref={inputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && filtered.length > 0) {
                  e.preventDefault();
                  onChange(filtered[0]);
                  setOpen(false);
                  setQuery('');
                } else if (e.key === 'Escape') {
                  setOpen(false);
                }
              }}
              placeholder="Search currency..."
              className="w-full bg-transparent text-[12px] text-[#fafafa] placeholder:text-[#71717a] focus:outline-none"
            />
          </div>

          <div className="max-h-60 overflow-y-auto">
            {filtered.map((item) => {
              const selected = value?.assetId === item.assetId;
              return (
                <button
                  key={item.assetId}
                  type="button"
                  onClick={() => {
                    onChange(item);
                    setOpen(false);
                    setQuery('');
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-[7px] px-2.5 py-1.5 text-left text-[12px] transition-colors cursor-pointer ${
                    selected
                      ? 'bg-[#d4af37]/15 text-[#e5c354]'
                      : 'text-[#e4e4e7] hover:bg-white/[0.04]'
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <CurrencyIcon
                      assetId={item.assetId}
                      displayName={item.displayName}
                      iconUrl={item.iconUrl}
                      size="sm"
                    />
                    <span className="truncate font-medium">{item.displayName}</span>
                  </div>
                  {item.priceEx > 0 && (
                    <span className="mono shrink-0 text-[11px] text-[#a1a1aa]">
                      {formatNumber(item.priceEx, 2)} ex
                    </span>
                  )}
                </button>
              );
            })}
            {filtered.length === 0 && (
              <div className="px-3 py-4 text-center text-[11.5px] text-[#71717a]">
                No matching currencies in catalog.
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
