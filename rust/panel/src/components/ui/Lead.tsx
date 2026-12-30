import type { ReactNode } from 'react';
import { ChevronDown } from 'lucide-react';
import { cn } from './cn';

/**
 * The one thing a detail page is about: what it is, how it stands and the next step, on one
 * surface at the top. A page has one, and nothing else on the page is written as large.
 */
export function Lead({ mark, title, state, line, action, children, className, ...props }: {
  mark?: ReactNode; title: ReactNode; /** One status, beside the title. */ state?: ReactNode; /** What is said of it in one quiet line. */ line?: ReactNode;
  /** The next step; its first button is the page's solid one. */ action?: ReactNode; children?: ReactNode; className?: string; 'data-tour'?: string;
}) {
  return (
    <section data-lead="" className={cn('flex min-w-0 flex-col gap-5 rounded-xl border border-border bg-surface p-5 shadow-xs md:p-6', className)} {...props}>
      <div className="flex min-w-0 flex-wrap items-start justify-between gap-x-6 gap-y-4">
        <div className="flex min-w-0 flex-1 basis-72 items-start gap-4">
          {mark}
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5">
              <h2 className="min-w-0 break-words font-display text-h2 font-semibold leading-8 [overflow-wrap:anywhere]">{title}</h2>
              {state}
            </div>
            {line && <div className="mt-1 text-sm text-muted-foreground">{line}</div>}
          </div>
        </div>
        {action}
      </div>
      {children}
    </section>
  );
}

export interface LeadNumber { label: string; value: ReactNode; under?: ReactNode }

/** The few numbers that say how it goes; the first is the one to read. */
export function LeadNumbers({ items }: { items: LeadNumber[] }) {
  if (items.length === 0) return null;
  return (
    <dl className="grid min-w-0 grid-cols-2 gap-x-8 gap-y-4 border-t border-border pt-5 sm:flex sm:flex-wrap sm:gap-x-12">
      {items.map(({ label, value, under }, i) => (
        <div key={label} className={cn('min-w-0', i === 0 && 'max-sm:col-span-2')}>
          <dt className="text-caption text-muted-foreground">{label}</dt>
          <dd className={cn('mt-0.5 break-words tabular-nums', i === 0 ? 'text-h2 font-semibold leading-8' : 'text-base font-medium leading-8')}>{value}</dd>
          {under}
        </div>
      ))}
    </dl>
  );
}

/** What is read only when it is asked for. */
export function More({ title, children, className, open }: { title: ReactNode; children: ReactNode; className?: string; /** It starts open: something in it asks for a look. */ open?: boolean }) {
  return (
    <details open={open} className={cn('group min-w-0', className)}>
      <summary className="flex min-h-9 cursor-pointer list-none items-center gap-1.5 rounded text-caption font-medium text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
        <ChevronDown className="h-4 w-4 shrink-0 -rotate-90 transition-transform group-open:rotate-0 rtl:rotate-90" aria-hidden="true" />{title}
      </summary>
      <div className="pt-2">{children}</div>
    </details>
  );
}
