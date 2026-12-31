import { useId, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ChevronDown, CheckCircle2, CircleDashed, HelpCircle, XCircle, Contrast } from 'lucide-react';
import { getQuality, type QualityAnswer } from '@/api/quality';
import { useSession } from '@/auth/useSession';
import { cn } from '@/components/ui';

const MARKS = {
  missing: { Icon: XCircle, tone: 'text-danger' },
  partly: { Icon: Contrast, tone: 'text-warning' },
  unproven: { Icon: HelpCircle, tone: 'text-muted-foreground' },
  open: { Icon: CircleDashed, tone: 'text-muted-foreground' },
  met: { Icon: CheckCircle2, tone: 'text-success' },
} as const;
type Mark = keyof typeof MARKS;
const ORDER = Object.keys(MARKS) as Mark[];
const markOf = (a: QualityAnswer): Mark => a.state ?? 'open';

/** "fault_tolerance" as it reads: "Fault tolerance". */
export const questionName = (id: string) => id.charAt(0).toUpperCase() + id.slice(1).replace(/_/g, ' ');

export function useModuleQuality(module: string) {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ['module-quality', workspaceId, module], queryFn: async () => (await getQuality(module))[0] ?? null, enabled: !!workspaceId, retry: false });
}

/** How a module answers what every module is asked: what is missing first, each reason one tap away. */
export function QualityList({ answers }: { answers: QualityAnswer[] | undefined }) {
  const { t } = useTranslation();
  const heading = useId();
  const [open, setOpen] = useState<string | null>(null);
  if (!answers?.length) return null;
  const groups = ORDER.map((mark) => ({ mark, of: answers.filter((a) => markOf(a) === mark) })).filter((g) => g.of.length);
  return (
    <section aria-labelledby={heading} className="min-w-0">
      <h2 id={heading} className="mb-3 flex items-baseline justify-between gap-3 text-base font-semibold">
        {t('quality.title')}
        <span className="text-sm font-normal tabular-nums text-muted-foreground">{t('quality.met', { n: answers.filter((a) => a.state === 'met').length, of: answers.length })}</span>
      </h2>
      <div className="flex flex-col gap-4">
        {groups.map(({ mark, of }) => {
          const { Icon, tone } = MARKS[mark];
          return (
            <div key={mark}>
              <p className="mb-1 flex items-center gap-1.5 text-caption font-medium text-muted-foreground"><Icon className={cn('h-4 w-4 shrink-0', tone)} aria-hidden="true" />{t(`quality.state.${mark}`)}</p>
              <ul className="grid gap-x-6 sm:grid-cols-2">
                {of.map((a) => {
                  const shown = open === a.question;
                  return (
                    <li key={a.question} className={cn('min-w-0 border-b border-border', shown && 'sm:col-span-2')}>
                      <button type="button" aria-expanded={shown} onClick={() => setOpen(shown ? null : a.question)} className="flex min-h-9 w-full items-center justify-between gap-2 text-start text-sm touch:min-h-11">
                        {questionName(a.question)}
                        <ChevronDown className={cn('h-4 w-4 shrink-0 text-muted-foreground', shown && 'rotate-180')} aria-hidden="true" />
                      </button>
                      {shown && (
                        <div className="space-y-1 pb-3 text-sm [overflow-wrap:anywhere]">
                          <p className="font-medium">{a.asks}</p>
                          {a.why && <p className="text-muted-foreground">{a.why}</p>}
                          {a.by === 'maker' && <p className="text-caption text-muted-foreground">{t('quality.makers')}</p>}
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          );
        })}
      </div>
    </section>
  );
}

export function ModuleQuality({ module }: { module: string }) {
  return <QualityList answers={useModuleQuality(module).data?.answers} />;
}
