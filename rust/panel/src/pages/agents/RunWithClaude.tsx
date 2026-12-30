import { Check, ExternalLink } from 'lucide-react';
import type { ReactNode } from 'react';
import { CopyField } from '@/components/CopyField';
import { Button, cn } from '@/components/ui';
import { useAgentCopy } from './copy';
import { useMcpUrl } from '@/auth/useMcpUrl';

/**
 * What a scheduled run is told. It names no kind of work: Jeeta's own list says what to do and
 * how (`work.pending`), so a task set up today does what Jeeta learns to give tomorrow.
 */
export const JOB_TEXT = `You are the worker of my Jeeta workspace. Use the Jeeta connector's tools.
1. Call jeeta_work_checkin. If it lists work, read jeeta_strategy_knowledge_get: what the business does, its voice and its rules. Never write against them.
2. Do every item your permissions allow, most urgent first, exactly as its hint says, also a kind of work you have not seen before. Leave only what the hint gives to a person.
3. Look at every picture yourself before you use it. Invent no fact, price, date or customer.
4. Do not write to a customer and do not spend money.
5. Call jeeta_work_pending again and go on until nothing you can do is left.
End with one short line per item in the language of my business: what you did, or what it waits for.`;

const CONNECTORS = 'https://claude.ai/customize/connectors';
const TASKS = 'https://claude.ai/code/routines';

function Step({ n, done, title, children }: { n: number; done: boolean; title: string; children?: ReactNode }) {
  return (
    <li className="flex min-w-0 gap-3">
      <span aria-hidden="true" className={cn('flex h-7 w-7 shrink-0 items-center justify-center rounded-full border text-sm font-medium', done ? 'border-primary bg-primary text-primary-foreground' : 'border-border text-muted-foreground')}>
        {done ? <Check className="h-4 w-4" /> : n}
      </span>
      <div className="min-w-0 flex-1 space-y-2 pt-0.5">
        <h3 className={cn('font-medium', done && 'text-muted-foreground')}>{title}</h3>
        {!done && children}
      </div>
    </li>
  );
}

function Open({ href, label, next }: { href: string; label: string; next: boolean }) {
  return (
    <Button asChild size="sm" variant={next ? 'primary' : 'outline'}>
      <a href={href} target="_blank" rel="noreferrer">{label}<ExternalLink className="h-4 w-4" aria-hidden="true" /></a>
    </Button>
  );
}

/**
 * Setting a Claude account to work here on its own hours, for somebody who has never done it:
 * the connector, then the hourly task with the words it needs. `connected`: a connector was
 * approved already; the second step closes by itself, with the card, once an agent comes.
 */
export function RunWithClaude({ connected }: { connected: boolean }) {
  const copy = useAgentCopy();
  const url = useMcpUrl();
  return (
    <section aria-label={copy('runTitle')} className="min-w-0 max-w-3xl rounded-lg border border-border bg-surface p-4 sm:p-5">
      <h2 className="mb-4 font-display text-h3">{copy('runTitle')}</h2>
      <ol className="space-y-5">
        <Step n={1} done={connected} title={copy('runConnect')}>
          <CopyField label={copy('mcpUrl')} value={url} />
          <Open href={CONNECTORS} label={copy('runOpenConnectors')} next={!connected} />
        </Step>
        <Step n={2} done={false} title={copy('runTask')}>
          <CopyField label={copy('jobText')} value={JOB_TEXT} multiline />
          <Open href={TASKS} label={copy('runOpenTasks')} next={connected} />
        </Step>
      </ol>
    </section>
  );
}
