import * as React from 'react';
import { Tooltip as RadixTooltip } from 'radix-ui';
import { cn } from '@/lib/utils';

export const TooltipProvider = RadixTooltip.Provider;
export const Tooltip = RadixTooltip.Root;
export const TooltipTrigger = RadixTooltip.Trigger;

export function TooltipContent({
  className,
  sideOffset = 6,
  ...props
}: React.ComponentProps<typeof RadixTooltip.Content>) {
  return (
    <RadixTooltip.Portal>
      <RadixTooltip.Content
        sideOffset={sideOffset}
        className={cn(
          'z-50 rounded-[7px] border border-[var(--obsidian-edge)] bg-[var(--obsidian-top)] px-3 py-1.5 text-xs text-[var(--text-primary)] shadow-[0_8px_20px_rgba(0,0,0,0.85)]',
          className,
        )}
        {...props}
      />
    </RadixTooltip.Portal>
  );
}
