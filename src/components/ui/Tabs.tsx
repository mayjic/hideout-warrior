import type { ReactNode } from 'react';
import { cn } from '@/lib/utils';

export interface TabOption<T extends string> {
  id: T;
  label: string;
  count?: string | number;
  icon?: ReactNode;
}

export interface TabsProps<T extends string> {
  tabs: ReadonlyArray<TabOption<T>>;
  value: T;
  onChange: (value: T) => void;
  className?: string;
}

export function Tabs<T extends string>({
  tabs,
  value,
  onChange,
  className,
}: TabsProps<T>) {
  return (
    <div
      role="tablist"
      className={cn(
        'inline-flex flex-wrap items-center gap-1 self-start rounded-[10px] border border-[#27272a] bg-[#111113] p-1 shadow-[inset_0_1px_0_rgba(255,255,255,0.02)]',
        className
      )}
    >
      {tabs.map((tab) => {
        const active = tab.id === value;
        return (
          <button
            key={tab.id}
            role="tab"
            type="button"
            aria-selected={active}
            onClick={() => onChange(tab.id)}
            className={cn(
              'inline-flex items-center gap-2 rounded-[7px] border px-3 py-1.5 text-[12.5px] font-medium transition-all duration-150 cursor-pointer',
              active
                ? 'border-[#3f3f46] bg-[#1a1a1f] text-[#fafafa] shadow-[0_1px_2px_rgba(0,0,0,0.4),inset_0_1px_0_rgba(255,255,255,0.05)]'
                : 'border-transparent bg-transparent text-[#a1a1aa] hover:text-[#fafafa]'
            )}
          >
            {tab.icon && (
              <span className={cn('shrink-0', active ? 'text-[#d4af37]' : 'text-[#71717a]')}>
                {tab.icon}
              </span>
            )}
            <span>{tab.label}</span>
            {tab.count !== undefined && (
              <span
                className={cn(
                  'mono rounded-full px-1.5 py-0 text-[10.5px]',
                  active
                    ? 'bg-[#d4af37]/14 text-[#e5c354]'
                    : 'bg-white/[0.06] text-[#a1a1aa]'
                )}
              >
                {tab.count}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
