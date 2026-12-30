import { Radio } from 'lucide-react';
import { Link } from 'react-router-dom';
import { useFlowCopy } from './copy';

/** The way from a module to what passes through it now; apart from the page, which is fetched when opened. */
export function LiveLink({ module }: { module: string }) {
  const copy = useFlowCopy();
  return <Link to={`/live?module=${encodeURIComponent(module)}`} className="inline-flex items-center gap-1 rounded text-xs text-muted-foreground hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><Radio className="h-3.5 w-3.5" aria-hidden="true" />{copy('live')}</Link>;
}
