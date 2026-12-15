import type { HTMLAttributes, ReactNode } from 'react';
import { cn } from '@/lib/utils';

export type BadgeVariant = 'gold' | 'emerald' | 'rose' | 'amber' | 'indigo' | 'zinc';

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
  dot?: boolean;
  children?: ReactNode;
}

const BADGE_VARIANTS: Record<BadgeVariant, string> = {
  gold: 'bg-[#d4af37]/11 text-[#e5c354] border-[#d4af37]/32',
  emerald: 'bg-[#10b981]/11 text-[#34d399] border-[#10b981]/28',
  rose: 'bg-[#f43f5e]/11 text-[#fb7185] border-[#f43f5e]/30',
  amber: 'bg-[#f59e0b]/11 text-[#fbbf24] border-[#f59e0b]/28',
  indigo: 'bg-[#818cf8]/11 text-[#a5b4fc] border-[#818cf8]/28',
  zinc: 'bg-[#1c1c21] text-[#a1a1aa] border-[#27272a]',
};

const DOT_VARIANTS: Record<BadgeVariant, string> = {
  gold: 'bg-[#d4af37] shadow-[0_0_8px_rgba(212,175,55,0.5)]',
  emerald: 'bg-[#10b981] shadow-[0_0_8px_rgba(16,185,129,0.55)]',
  rose: 'bg-[#f43f5e]',
  amber: 'bg-[#f59e0b]',
  indigo: 'bg-[#818cf8]',
  zinc: 'bg-[#71717a]',
};

export function Badge({
  variant = 'zinc',
  dot = false,
  className,
  children,
  ...props
}: BadgeProps) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 rounded-[6px] border px-2 py-[2px] text-[11px] font-semibold tracking-[0.01em] whitespace-nowrap',
        BADGE_VARIANTS[variant],
        className
      )}
      {...props}
    >
      {dot && <span className={cn('h-[6px] w-[6px] shrink-0 rounded-full', DOT_VARIANTS[variant])} />}
      {children}
    </span>
  );
}
