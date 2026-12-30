import { cn } from './cn';

const FOCUS = 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

/** A page's own sections: underlined, on the edge of what they switch. */
export function lineTab(on: boolean): string {
  return cn(
    '-mb-px inline-flex h-9 touch:min-h-11 shrink-0 items-center gap-1.5 whitespace-nowrap border-b-2 text-caption font-medium transition-colors', FOCUS,
    on ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
  );
}

/** A filter over one list: boxed, so it is never taken for a section of the page. */
export function filterChip(on: boolean): string {
  return cn(
    'inline-flex h-8 touch:min-h-11 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border px-2.5 text-caption font-medium transition-colors', FOCUS,
    on ? 'border-primary bg-primary/10 text-primary' : 'border-border bg-surface text-muted-foreground hover:border-border-strong hover:text-foreground',
  );
}
