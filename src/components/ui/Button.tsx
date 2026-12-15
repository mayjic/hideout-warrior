import type { ButtonHTMLAttributes, ReactNode } from 'react';
import { cn } from '@/lib/utils';

export type ButtonVariant = 'default' | 'gold' | 'emerald' | 'danger' | 'ghost';
export type ButtonSize = 'sm' | 'md' | 'icon';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  children?: ReactNode;
}

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  default:
    'border-[#27272a] bg-[#141417] text-[#fafafa] hover:bg-[#1a1a1f] hover:border-[#3f3f46]',
  gold:
    'border-[#d4af37]/35 bg-gradient-to-b from-[#d4af37]/22 to-[#d4af37]/11 text-[#f6e08b] hover:from-[#d4af37]/30 hover:to-[#d4af37]/18 hover:border-[#d4af37]',
  emerald:
    'border-[#10b981]/30 bg-[#10b981]/12 text-[#34d399] hover:bg-[#10b981]/20 hover:border-[#10b981]/60',
  danger:
    'border-[#f43f5e]/30 bg-[#f43f5e]/12 text-[#fb7185] hover:bg-[#f43f5e]/20 hover:border-[#f43f5e]/60',
  ghost:
    'border-transparent bg-transparent text-[#a1a1aa] hover:bg-[#1a1a1f] hover:text-[#fafafa] hover:border-[#27272a]',
};

const SIZE_CLASSES: Record<ButtonSize, string> = {
  sm: 'h-7 px-2.5 text-[11.5px] rounded-[7px] gap-1.5',
  md: 'h-8 px-3 text-[12.5px] rounded-[8px] gap-1.5',
  icon: 'h-8 w-8 p-0 rounded-[8px]',
};

export function Button({
  variant = 'default',
  size = 'md',
  className,
  type = 'button',
  disabled,
  ...props
}: ButtonProps) {
  return (
    <button
      type={type}
      disabled={disabled}
      className={cn(
        'inline-flex items-center justify-center border font-medium whitespace-nowrap transition-all duration-150 select-none cursor-pointer active:translate-y-px disabled:opacity-45 disabled:pointer-events-none',
        VARIANT_CLASSES[variant],
        SIZE_CLASSES[size],
        className
      )}
      {...props}
    />
  );
}
