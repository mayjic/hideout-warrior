import * as React from 'react';
import { cva, type VariantProps } from 'class-variance-authority';
import { cn } from '@/lib/utils';

export const badgeVariants = cva(
  'inline-flex items-center justify-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-semibold tracking-wide whitespace-nowrap transition-colors',
  {
    variants: {
      variant: {
        default:
          'border-[var(--accent-dim)] bg-[var(--obsidian-hover)] text-[var(--accent-bright)]',
        secondary:
          'border-[var(--obsidian-edge)] bg-[var(--obsidian-recess)] text-[var(--text-secondary)]',
        outline:
          'border-[var(--obsidian-edge)] bg-transparent text-[var(--text-primary)]',
        destructive:
          'border-[var(--red-border)] bg-red-950/60 text-[var(--red)]',
        success:
          'border-[var(--green-border)] bg-[var(--green-bg)] text-[var(--green)]',
        info:
          'border-sky-400/40 bg-sky-500/15 text-sky-200',
        accent:
          'border-[var(--badge-med-border)] bg-[var(--badge-med-bg)] text-[var(--badge-med-color)]',
      },
    },
    defaultVariants: {
      variant: 'default',
    },
  },
);

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>,
    VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
}
