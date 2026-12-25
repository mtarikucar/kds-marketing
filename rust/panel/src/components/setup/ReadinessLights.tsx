import type { ReactNode } from 'react';
import { AlertTriangle, Check, HelpCircle, X } from 'lucide-react';
import { stops, type CheckState, type ReadinessCheck } from '@/api/readiness';
import { Button, cn } from '@/components/ui';

/** How a module says one of its checks: its name and, when the person can repair it, the button. */
export interface LightText {
  label: string;
  /** What to show when nothing was found (a value the server gave wins). */
  value?: string;
  /** What stands for the check in one word when it is fine; its name otherwise. */
  short?: string;
  fix?: string;
}

const LOOK: Record<CheckState, { icon: typeof Check; dot: string; box: string }> = {
  ok: { icon: Check, dot: 'bg-success text-success-foreground', box: 'border-border bg-surface' },
  missing: { icon: X, dot: 'bg-danger text-danger-foreground', box: 'border-danger/30 bg-danger-subtle' },
  failing: { icon: AlertTriangle, dot: 'bg-danger text-danger-foreground', box: 'border-danger/30 bg-danger-subtle' },
  unknown: { icon: HelpCircle, dot: 'bg-warning text-warning-foreground', box: 'border-border bg-surface' },
};

/**
 * Whether a module can be used right now, one light per thing it needs: its state, what was
 * found, and the one button that repairs it. Any module draws its own checks with it.
 */
export function ReadinessLights({
  title,
  checks,
  text,
  onFix,
  busy,
  actions,
  quiet = false,
  className,
}: {
  title: string;
  checks: readonly ReadinessCheck[];
  text: (check: ReadinessCheck) => LightText;
  onFix: (check: ReadinessCheck) => void;
  /** The key of the check being repaired. */
  busy?: string | null;
  /** Beside the title: checking again. */
  actions?: ReactNode;
  /** What is fine says so in one line, and only what needs the person takes room: above a page in use. */
  quiet?: boolean;
  className?: string;
}) {
  const ready = !checks.some(stops);
  const fine = quiet ? checks.filter((c) => c.state === 'ok') : [];
  const shown = checks.filter((c) => !fine.includes(c));
  return (
    <section aria-label={title} data-ready={ready} className={cn('flex flex-col gap-3', className)}>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <h2 className="flex items-center gap-2 text-sm font-medium">
          <span aria-hidden="true" className={cn('h-3 w-3 rounded-full', ready ? 'bg-success' : 'bg-danger')} />
          {title}
        </h2>
        <ul className="flex min-w-0 flex-1 flex-wrap gap-x-4 gap-y-1">
          {fine.map((check) => {
            const said = text(check);
            return (
              <li key={check.key} data-check={check.key} data-state="ok" title={said.label} className="flex items-center gap-1.5 text-caption tabular-nums text-muted-foreground">
                <Check aria-hidden="true" className="h-3.5 w-3.5 text-success" strokeWidth={3} />
                <span className="sr-only">{said.label}: </span>
                {check.value ?? said.short ?? said.label}
              </li>
            );
          })}
        </ul>
        {actions}
      </div>
      {shown.length > 0 && <ul className="grid gap-2 sm:grid-cols-[repeat(auto-fit,minmax(16rem,1fr))]">
        {shown.map((check) => {
          const { icon: Icon, dot, box } = LOOK[check.state];
          const said = text(check);
          const value = check.value ?? said.value;
          return (
            <li key={check.key} data-check={check.key} data-state={check.state} className={cn('flex min-w-0 items-center gap-3 rounded-xl border px-3 py-2.5', box)}>
              <span aria-hidden="true" className={cn('flex h-6 w-6 shrink-0 items-center justify-center rounded-full', dot)}>
                <Icon className="h-3.5 w-3.5" strokeWidth={3} />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block text-caption text-muted-foreground">{said.label}</span>
                {value && <span className="block break-words text-sm font-medium tabular-nums">{value}</span>}
              </span>
              {check.fix && said.fix && (
                <Button size="sm" variant={stops(check) ? 'primary' : 'outline'} loading={busy === check.key} onClick={() => onFix(check)}>
                  {said.fix}
                </Button>
              )}
            </li>
          );
        })}
      </ul>}
    </section>
  );
}
