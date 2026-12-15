import type { HTMLAttributes, ReactNode } from 'react';
import { cn } from '@/lib/utils';

export type CardVariant = 'default' | 'elevated' | 'gold';

export interface CardProps extends HTMLAttributes<HTMLDivElement> {
  variant?: CardVariant;
  children?: ReactNode;
}

const CARD_VARIANTS: Record<CardVariant, string> = {
  default:
    'bg-[#111113] border-[#27272a] shadow-[inset_0_1px_0_rgba(255,255,255,0.03)]',
  elevated:
    'bg-[#141417] border-[#27272a] shadow-[inset_0_1px_0_rgba(255,255,255,0.035)]',
  gold:
    'bg-gradient-to-b from-[#d4af37]/[0.07] via-[#111113]/95 to-[#111113] border-[#d4af37]/32 shadow-[inset_0_1px_0_rgba(212,175,55,0.14)]',
};

export function Card({ variant = 'default', className, ...props }: CardProps) {
  return (
    <div
      className={cn('rounded-[12px] border', CARD_VARIANTS[variant], className)}
      {...props}
    />
  );
}

export function CardHeader({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        'flex items-center justify-between gap-3 border-b border-[#1e1e22] px-[18px] py-[14px]',
        className
      )}
      {...props}
    />
  );
}

export function CardTitle({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        'flex items-center gap-2 text-[13.5px] font-semibold tracking-[-0.01em] text-[#fafafa]',
        className
      )}
      {...props}
    />
  );
}

export function CardDescription({ className, ...props }: HTMLAttributes<HTMLParagraphElement>) {
  return (
    <p
      className={cn('mt-0.5 text-[12px] text-[#71717a]', className)}
      {...props}
    />
  );
}

export function CardContent({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('px-[18px] py-[16px]', className)} {...props} />;
}
