import type { SelectHTMLAttributes } from 'react';
import { cn } from '@/lib/utils';

export interface SelectProps extends SelectHTMLAttributes<HTMLSelectElement> {
  mono?: boolean;
}

export function Select({ mono = false, className, children, ...props }: SelectProps) {
  return (
    <select
      className={cn(
        'rounded-[8px] border border-[#27272a] bg-[#0c0c0e] px-2.5 py-1.5 text-[12.5px] text-[#fafafa] outline-none transition-colors focus:border-[#d4af37]/45 disabled:opacity-50 cursor-pointer',
        mono && 'mono',
        className
      )}
      {...props}
    >
      {children}
    </select>
  );
}
