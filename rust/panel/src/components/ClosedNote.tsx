import type { ReactNode } from 'react';
import { Lock } from 'lucide-react';
import { cn } from '@/components/ui';

/** Why something cannot be done now, quietly, in the place of its button or beside it. */
export function ClosedNote({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <span role="status" className={cn('flex items-center gap-2 text-sm text-muted-foreground', className)}>
      <Lock className="h-4 w-4 shrink-0" aria-hidden="true" />
      {children}
    </span>
  );
}
