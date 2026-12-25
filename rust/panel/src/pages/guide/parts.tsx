import type { ComponentProps, ReactNode } from 'react';
import type { LucideIcon } from 'lucide-react';
import { Bot, Loader2 } from 'lucide-react';
import { Link } from 'react-router-dom';
import type { NeedKey } from '@/api/types';
import { AgentWakeLine } from '@/components/AgentWakeLine';
import { Button, Input, cn } from '@/components/ui';
import { useNeedWake } from '@/lib/wake';
import type { GuideDraft } from './draft';

/** What each step of a module gets from the frame around it. */
export interface StepProps {
  /** The step to show, by its key. */
  step: string;
  draft: GuideDraft;
  /** The account the module works through, as a requirement line. */
  account?: string;
  /** After a step's work was saved: everything is read again and the server says what comes next. */
  done: () => Promise<unknown>;
}

/** One labelled line, large enough to be the only thing on the page. */
export function Line({ label, ...props }: { label: string } & ComponentProps<typeof Input>) {
  return (
    <label className="block min-w-0 space-y-1.5 text-sm">
      <span className="font-medium">{label}</span>
      <Input autoComplete="off" {...props} className={cn('h-11', props.className)} />
    </label>
  );
}

/** A choice that is the whole answer: one tap and the step is over. */
export function Choice({ icon: Icon, title, sub, onClick, disabled, children }: {
  icon: LucideIcon; title: string; sub?: string; onClick: () => void; disabled?: boolean; children?: ReactNode;
}) {
  return (
    <button
      type="button" onClick={onClick} disabled={disabled}
      className="flex min-w-0 items-center gap-4 rounded-2xl border border-border bg-surface p-5 text-start shadow-sm transition-colors hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
    >
      <span aria-hidden="true" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-primary-50 dark:bg-primary-950 text-primary"><Icon className="h-5 w-5" /></span>
      <span className="min-w-0 flex-1">
        <span className="block font-medium [overflow-wrap:anywhere]">{title}</span>
        {sub && <span className="block text-sm text-muted-foreground">{sub}</span>}
        {children}
      </span>
    </button>
  );
}

/** An agent has the work: what it was given, whether one is connected, and the way to do it oneself. */
export function AgentWaits({ need, title, what, words, onInstead }: {
  need: NeedKey; title: string; what: ReactNode;
  words: { noAgent: string; connect: string; instead?: string };
  /** Left out where only an agent does the work. */
  onInstead?: () => void;
}) {
  const none = useNeedWake(need)?.state === 'no_agent';
  return (
    <div role="status" className="flex flex-col gap-4 rounded-2xl border border-border bg-surface p-6 shadow-sm">
      <div className="flex items-center gap-4">
        <span aria-hidden="true" className={cn('flex h-11 w-11 shrink-0 items-center justify-center rounded-xl', none ? 'bg-warning-subtle text-warning' : 'bg-primary-50 dark:bg-primary-950 text-primary')}>
          {none ? <Bot className="h-5 w-5" /> : <Loader2 className="h-5 w-5 animate-spin motion-reduce:animate-none" />}
        </span>
        <div className="min-w-0">
          <p className="font-medium">{none ? words.noAgent : title}</p>
          <p className="line-clamp-2 text-sm text-muted-foreground [overflow-wrap:anywhere]">{what}</p>
        </div>
      </div>
      <AgentWakeLine need={need} waiting={1} />
      <div className="flex flex-wrap gap-2">
        {none && <Button asChild><Link to="/agents">{words.connect}</Link></Button>}
        {onInstead && <Button variant="outline" onClick={onInstead}>{words.instead}</Button>}
      </div>
    </div>
  );
}

/** The box a step's form sits in. */
export const formClass = 'flex flex-col gap-5 rounded-2xl border border-border bg-surface p-6 shadow-sm';
