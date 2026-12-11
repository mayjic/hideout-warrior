import * as React from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { cn } from '@/lib/utils';

interface PaginationCtx {
  page: number;
  pageCount: number;
  onPageChange: (page: number) => void;
}

const Ctx = React.createContext<PaginationCtx>({
  page: 1,
  pageCount: 1,
  onPageChange: () => {},
});

export function Pagination({
  page,
  pageCount,
  onPageChange,
  className,
  children,
}: {
  page: number;
  pageCount: number;
  onPageChange: (p: number) => void;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <Ctx.Provider value={{ page, pageCount, onPageChange }}>
      <nav aria-label="Pagination" className={cn('flex items-center', className)}>
        {children}
      </nav>
    </Ctx.Provider>
  );
}

export function PaginationContent({
  className,
  ...props
}: React.HTMLAttributes<HTMLUListElement>) {
  return <ul className={cn('flex items-center gap-1.5', className)} {...props} />;
}

export function PaginationItem({
  className,
  ...props
}: React.HTMLAttributes<HTMLLIElement>) {
  return <li className={cn('list-none', className)} {...props} />;
}

export function PaginationLink({
  page: targetPage,
  className,
  children,
}: {
  page: number;
  className?: string;
  children: React.ReactNode;
}) {
  const { page, onPageChange } = React.useContext(Ctx);
  const active = page === targetPage;
  return (
    <button
      type="button"
      onClick={() => onPageChange(targetPage)}
      className={cn(
        'inline-flex h-8 min-w-8 items-center justify-center rounded-[6px] border px-2 font-mono text-xs font-semibold transition-colors cursor-pointer',
        active
          ? 'border-[var(--accent)] bg-[var(--accent-dim)] text-[var(--accent-bright)]'
          : 'border-[var(--obsidian-edge)] bg-[var(--obsidian-recess)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--obsidian-hover)]',
        className,
      )}
    >
      {children}
    </button>
  );
}

export function PaginationPrevious({ className }: { className?: string }) {
  const { page, onPageChange } = React.useContext(Ctx);
  const disabled = page <= 1;
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={() => onPageChange(Math.max(1, page - 1))}
      className={cn(
        'inline-flex h-8 items-center gap-1 rounded-[6px] border border-[var(--obsidian-edge)] bg-[var(--obsidian-recess)] px-2.5 text-xs font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--obsidian-hover)] disabled:opacity-40 cursor-pointer disabled:cursor-not-allowed',
        className,
      )}
    >
      <ChevronLeft className="h-3.5 w-3.5" /> Prev
    </button>
  );
}

export function PaginationNext({ className }: { className?: string }) {
  const { page, pageCount, onPageChange } = React.useContext(Ctx);
  const disabled = page >= pageCount;
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={() => onPageChange(Math.min(pageCount, page + 1))}
      className={cn(
        'inline-flex h-8 items-center gap-1 rounded-[6px] border border-[var(--obsidian-edge)] bg-[var(--obsidian-recess)] px-2.5 text-xs font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--obsidian-hover)] disabled:opacity-40 cursor-pointer disabled:cursor-not-allowed',
        className,
      )}
    >
      Next <ChevronRight className="h-3.5 w-3.5" />
    </button>
  );
}
