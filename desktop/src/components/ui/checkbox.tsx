import * as React from 'react';
import { Checkbox as RadixCheckbox } from 'radix-ui';
import { Check } from 'lucide-react';
import { cn } from '@/lib/utils';

export function Checkbox({
  className,
  ...props
}: React.ComponentProps<typeof RadixCheckbox.Root>) {
  return (
    <RadixCheckbox.Root
      className={cn(
        'flex h-4 w-4 shrink-0 items-center justify-center rounded-[4px] border-[1.5px] border-[var(--obsidian-edge)] bg-[var(--obsidian-recess)] shadow-[inset_0_1px_3px_rgba(0,0,0,0.85)] transition-colors cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)] data-[state=checked]:border-[var(--accent)] data-[state=checked]:bg-[var(--accent-dim)] data-[state=checked]:text-[var(--accent-bright)]',
        className,
      )}
      {...props}
    >
      <RadixCheckbox.Indicator>
        <Check className="h-3 w-3 stroke-[3]" />
      </RadixCheckbox.Indicator>
    </RadixCheckbox.Root>
  );
}
