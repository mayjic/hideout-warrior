import * as React from 'react';
import { cn } from '@/lib/utils';

export interface CardProps extends React.HTMLAttributes<HTMLDivElement> {
  gem?: 'primary' | 'alt' | 'none';
  hud?: boolean;
}

export function Card({ className, gem = 'primary', hud = false, ...props }: CardProps) {
  return (
    <div
      className={cn(
        hud ? 'obsidian-hud' : 'obsidian-panel',
        gem !== 'none' && 'obsidian-panel-gems',
        gem === 'alt' && 'obsidian-panel-alt',
        'text-[var(--text-primary)]',
        className,
      )}
      {...props}
    />
  );
}

export function CardHeader({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        'flex flex-col space-y-1 px-6 pt-5 pb-3 border-b border-[var(--obsidian-rim)]',
        className,
      )}
      {...props}
    />
  );
}

export function CardTitle({ className, ...props }: React.HTMLAttributes<HTMLHeadingElement>) {
  return (
    <h3
      className={cn(
        'font-display text-sm font-semibold tracking-wider text-[var(--silver-bright)] leading-snug',
        className,
      )}
      {...props}
    />
  );
}

export function CardDescription({ className, ...props }: React.HTMLAttributes<HTMLParagraphElement>) {
  return <p className={cn('text-xs text-[var(--text-secondary)]', className)} {...props} />;
}

export function CardContent({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('px-6 py-5', className)} {...props} />;
}
