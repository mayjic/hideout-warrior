import * as React from 'react';
import { DropdownMenu as RadixMenu } from 'radix-ui';
import { cn } from '@/lib/utils';

export const DropdownMenu = RadixMenu.Root;
export const DropdownMenuTrigger = RadixMenu.Trigger;

export function DropdownMenuContent({
  className,
  sideOffset = 6,
  ...props
}: React.ComponentProps<typeof RadixMenu.Content>) {
  return (
    <RadixMenu.Portal>
      <RadixMenu.Content
        sideOffset={sideOffset}
        className={cn(
          'z-50 min-w-[12rem] rounded-[9px] border-2 border-[var(--obsidian-edge)] bg-[var(--obsidian-mid)] p-2 text-[var(--text-primary)] shadow-[0_16px_36px_rgba(0,0,0,0.88)]',
          className,
        )}
        {...props}
      />
    </RadixMenu.Portal>
  );
}

export function DropdownMenuLabel({
  className,
  ...props
}: React.ComponentProps<typeof RadixMenu.Label>) {
  return (
    <RadixMenu.Label
      className={cn('px-2 py-1 text-xs font-semibold text-[var(--silver-bright)]', className)}
      {...props}
    />
  );
}

export function DropdownMenuSeparator({
  className,
  ...props
}: React.ComponentProps<typeof RadixMenu.Separator>) {
  return (
    <RadixMenu.Separator
      className={cn('my-1.5 h-px bg-[var(--obsidian-rim)]', className)}
      {...props}
    />
  );
}
