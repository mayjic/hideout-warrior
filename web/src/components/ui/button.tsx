import * as React from 'react';
import { Slot } from 'radix-ui';
import { cva, type VariantProps } from 'class-variance-authority';
import { cn } from '@/lib/utils';

export const buttonVariants = cva(
  'inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-[7px] font-semibold transition-all cursor-pointer disabled:pointer-events-none disabled:opacity-45 active:translate-y-[1px] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)]',
  {
    variants: {
      variant: {
        default:
          'border-[1.5px] border-[var(--obsidian-edge)] bg-[linear-gradient(180deg,#272b38_0%,#171a23_100%)] text-[var(--silver-bright)] shadow-[0_3px_8px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.16)] hover:brightness-115 hover:border-[var(--silver-mid)]',
        primary:
          'border-[1.5px] border-[var(--cta-border)] [background:var(--cta-bg)] text-[var(--cta-text)] shadow-[0_0_14px_var(--accent-glow),0_3px_8px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.35)] hover:brightness-110',
        secondary:
          'border-[1.5px] border-[var(--obsidian-rim)] bg-[var(--obsidian-recess)] text-[var(--text-secondary)] shadow-[inset_0_2px_5px_rgba(0,0,0,0.8)] hover:text-[var(--text-primary)] hover:border-[var(--obsidian-edge)]',
        outline:
          'border-[1.5px] border-[var(--obsidian-edge)] bg-transparent text-[var(--text-primary)] hover:bg-[var(--obsidian-hover)] hover:border-[var(--silver-mid)]',
        destructive:
          'border-[1.5px] border-red-400/50 bg-[linear-gradient(180deg,#7f1d1d_0%,#450a0a_100%)] text-red-100 shadow-[0_3px_8px_rgba(0,0,0,0.65)] hover:brightness-115',
        ghost:
          'border border-transparent bg-transparent text-[var(--text-secondary)] hover:bg-[var(--obsidian-hover)] hover:text-[var(--text-primary)]',
      },
      size: {
        default: 'h-9 px-3.5 text-[13.5px]',
        sm: 'h-7 px-2.5 text-xs rounded-[6px]',
        icon: 'h-9 w-9 p-0',
      },
    },
    defaultVariants: {
      variant: 'default',
      size: 'default',
    },
  },
);

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  asChild?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, asChild = false, ...props }, ref) => {
    const Comp = asChild ? Slot.Root : 'button';
    return (
      <Comp
        ref={ref}
        className={cn(buttonVariants({ variant, size, className }))}
        {...props}
      />
    );
  },
);
Button.displayName = 'Button';
