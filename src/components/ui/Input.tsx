import type { InputHTMLAttributes, ReactNode } from 'react';
import { cn } from '@/lib/utils';

export interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  mono?: boolean;
}

export function Input({ mono = false, className, ...props }: InputProps) {
  return (
    <input
      className={cn(
        'w-full rounded-[8px] border border-[#27272a] bg-[#0c0c0e] px-2.5 py-1.5 text-[12.5px] text-[#fafafa] placeholder:text-[#52525b] outline-none transition-colors focus:border-[#d4af37]/45 disabled:opacity-50',
        mono && 'mono',
        className
      )}
      {...props}
    />
  );
}

export interface FormFieldProps {
  label: string;
  hint?: ReactNode;
  children: ReactNode;
  className?: string;
}

export function FormField({ label, hint, children, className }: FormFieldProps) {
  return (
    <div className={cn('flex flex-col gap-1.5', className)}>
      <div className="flex items-center justify-between gap-2 text-[12px] font-medium text-[#a1a1aa]">
        <span>{label}</span>
        {hint && <span className="text-[11px] font-normal">{hint}</span>}
      </div>
      {children}
    </div>
  );
}
