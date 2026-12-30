import type { ReactNode } from 'react';
import { cn } from './cn';
import { useTabTitle } from '@/lib/tabTitle';

export interface EmptyStateProps {
  icon?: ReactNode;
  title: string;
  description?: ReactNode;
  action?: ReactNode;
  className?: string;
  /** Standalone error pages can supply the page's primary heading, which then names the browser tab too. */
  headingLevel?: 'h1' | 'h2' | 'p';
  /** Forwarded to the wrapper so callers can target the state in E2E. */
  'data-testid'?: string;
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  className,
  headingLevel: Heading = 'p',
  'data-testid': testId,
}: EmptyStateProps) {
  useTabTitle(Heading === 'h1' ? title : null);
  return (
    <div
      data-testid={testId}
      className={cn(
        'flex flex-col items-center justify-center gap-4 rounded-lg border border-border bg-surface px-6 py-12 text-center',
        className,
      )}
    >
      {icon && (
        <span className="text-muted-foreground" aria-hidden="true">
          {icon}
        </span>
      )}
      <div className="flex flex-col gap-1">
        <Heading className="font-display text-h3 text-foreground">{title}</Heading>
        {description && (
          <p className="max-w-md text-sm leading-6 text-muted-foreground">{description}</p>
        )}
      </div>
      {action && <div>{action}</div>}
    </div>
  );
}
