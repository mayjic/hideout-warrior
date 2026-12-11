import * as React from 'react';
import { Select as RadixSelect } from 'radix-ui';
import { Check, ChevronDown } from 'lucide-react';
import { cn } from '@/lib/utils';

export const Select = RadixSelect.Root;
export const SelectValue = RadixSelect.Value;

export function SelectTrigger({
  className,
  children,
  ...props
}: React.ComponentProps<typeof RadixSelect.Trigger>) {
  return (
    <RadixSelect.Trigger
      className={cn(
        'flex h-9 w-full items-center justify-between gap-2 rounded-[7px] border-[1.5px] border-[var(--obsidian-rim)] bg-[var(--obsidian-recess)] px-3 text-[13.5px] text-[var(--text-primary)] shadow-[inset_0_2px_6px_rgba(0,0,0,0.85)] focus:outline-none focus:border-[var(--accent)] disabled:opacity-50 cursor-pointer',
        className,
      )}
      {...props}
    >
      <span className="truncate">{children}</span>
      <RadixSelect.Icon asChild>
        <ChevronDown className="h-4 w-4 shrink-0 text-[var(--text-secondary)]" />
      </RadixSelect.Icon>
    </RadixSelect.Trigger>
  );
}

export function SelectContent({
  className,
  children,
  position = 'popper',
  ...props
}: React.ComponentProps<typeof RadixSelect.Content>) {
  return (
    <RadixSelect.Portal>
      <RadixSelect.Content
        position={position}
        sideOffset={4}
        className={cn(
          'z-50 min-w-[8rem] max-h-72 overflow-y-auto rounded-[8px] border-2 border-[var(--obsidian-edge)] bg-[var(--obsidian-mid)] p-1 text-[var(--text-primary)] shadow-[0_14px_30px_rgba(0,0,0,0.85)]',
          className,
        )}
        {...props}
      >
        <RadixSelect.Viewport className="w-full min-w-[var(--radix-select-trigger-width)]">
          {children}
        </RadixSelect.Viewport>
      </RadixSelect.Content>
    </RadixSelect.Portal>
  );
}

export function SelectItem({
  className,
  children,
  ...props
}: React.ComponentProps<typeof RadixSelect.Item>) {
  return (
    <RadixSelect.Item
      className={cn(
        'relative flex w-full cursor-pointer select-none items-center rounded-[5px] py-1.5 pl-7 pr-2.5 text-[13px] outline-none data-[highlighted]:bg-[var(--obsidian-hover)] data-[highlighted]:text-[var(--silver-bright)] data-[disabled]:opacity-45',
        className,
      )}
      {...props}
    >
      <span className="absolute left-2 flex h-3.5 w-3.5 items-center justify-center">
        <RadixSelect.ItemIndicator>
          <Check className="h-3.5 w-3.5 text-[var(--accent-bright)]" />
        </RadixSelect.ItemIndicator>
      </span>
      <RadixSelect.ItemText>{children}</RadixSelect.ItemText>
    </RadixSelect.Item>
  );
}
