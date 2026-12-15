import { cn } from '@/lib/utils';

export interface SwitchProps {
  checked: boolean;
  onCheckedChange: (next: boolean) => void;
  disabled?: boolean;
  label?: string;
  description?: string;
  className?: string;
}

export function Switch({
  checked,
  onCheckedChange,
  disabled = false,
  label,
  description,
  className,
}: SwitchProps) {
  const pill = (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onCheckedChange(!checked)}
      className={cn(
        'relative h-5 w-9 shrink-0 rounded-full border transition-all duration-150 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed',
        checked
          ? 'border-[#d4af37] bg-[#d4af37]/25'
          : 'border-[#3f3f46] bg-[#27272a]'
      )}
    >
      <span
        className={cn(
          'pointer-events-none absolute top-[2px] h-3.5 w-3.5 rounded-full transition-all duration-150',
          checked ? 'left-[18px] bg-[#e5c354]' : 'left-[2px] bg-[#a1a1aa]'
        )}
      />
    </button>
  );

  if (!label && !description) {
    return <span className={className}>{pill}</span>;
  }

  return (
    <div className={cn('flex items-center justify-between gap-3', className)}>
      <div className="min-w-0">
        {label && <div className="text-[12.5px] font-medium text-[#fafafa]">{label}</div>}
        {description && <div className="text-[11.5px] text-[#71717a]">{description}</div>}
      </div>
      {pill}
    </div>
  );
}
