import { Laptop } from 'lucide-react';
import { cn } from '@/components/ui';
import { useOwnModules } from '@/lib/director';
import { useDirectorWords } from './words';

/** Says on every page that this is the copy on this computer, never the live one. */
export function LocalMark({ collapsed = false }: { collapsed?: boolean }) {
  const copy = useDirectorWords();
  if (!useOwnModules().data?.local) return null;
  return (
    <p title={copy.localHint} className={cn('flex items-center gap-2 bg-warning-subtle py-1.5 text-xs font-medium text-warning', collapsed ? 'justify-center' : 'px-5')}>
      <Laptop className="h-3.5 w-3.5 shrink-0" aria-hidden="true" /><span className={collapsed ? 'sr-only' : undefined}>{copy.local}</span>
    </p>
  );
}
