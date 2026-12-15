import { CheckCircle2, AlertTriangle, Info, X } from 'lucide-react';
import type { ToastItem } from '@/types';
import { cn } from '@/lib/utils';

export interface ToastHostProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
}

export function ToastHost({ toasts, onDismiss }: ToastHostProps) {
  if (toasts.length === 0) return null;

  return (
    <div className="pointer-events-none fixed right-6 bottom-5 z-50 flex flex-col gap-2">
      {toasts.map((toast) => {
        const tone = toast.tone ?? 'gold';
        const borderClass =
          tone === 'emerald'
            ? 'border-[#10b981]/35'
            : tone === 'rose'
              ? 'border-[#f43f5e]/40'
              : tone === 'zinc'
                ? 'border-[#27272a]'
                : 'border-[#d4af37]/35';

        const icon =
          tone === 'emerald' ? (
            <CheckCircle2 className="h-4 w-4 shrink-0 text-[#34d399]" />
          ) : tone === 'rose' ? (
            <AlertTriangle className="h-4 w-4 shrink-0 text-[#fb7185]" />
          ) : (
            <Info className="h-4 w-4 shrink-0 text-[#e5c354]" />
          );

        return (
          <div
            key={toast.id}
            className={cn(
              'pointer-events-auto flex max-w-md items-center gap-2.5 rounded-[10px] border bg-[#141417] px-3.5 py-2.5 text-[12.5px] text-[#fafafa] shadow-[0_12px_32px_rgba(0,0,0,0.55)]',
              borderClass
            )}
          >
            {icon}
            <span className="flex-1 leading-snug">{toast.message}</span>
            <button
              type="button"
              onClick={() => onDismiss(toast.id)}
              className="rounded p-0.5 text-[#71717a] hover:text-[#fafafa] cursor-pointer"
              aria-label="Dismiss notification"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
