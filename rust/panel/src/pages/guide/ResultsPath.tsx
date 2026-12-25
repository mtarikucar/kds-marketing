import { useMutation, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Banknote, FileText, MessageCircle, ShoppingBag, type LucideIcon } from 'lucide-react';
import { getCompare, setGoal, type Goal } from '@/api/results';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { formatMoney } from '@/lib/format';
import { platformName } from '@/pages/posts/words';
import { ResultForm } from '../modules/AddResult';
import { Choice, formClass, type StepProps } from './parts';
import { useGuideWords } from './words';

const GOALS: [Goal, LucideIcon][] = [['sales', ShoppingBag], ['revenue', Banknote], ['conversations', MessageCircle], ['leads', FileText]];

function useSources() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ['results-compare', workspaceId, 'guide'], queryFn: () => getCompare(), enabled: !!workspaceId });
}

export function ResultsStep({ step, done }: StepProps) {
  const copy = useGuideWords().results;
  const sources = useSources();
  const choose = useMutation({ mutationFn: (goal: Goal) => setGoal({ goal }), onSuccess: done });
  if (step === 'goal') {
    return (
      <div className="flex flex-col gap-4">
        <div className="grid gap-4 sm:grid-cols-2">
          {GOALS.map(([goal, icon]) => <Choice key={goal} icon={icon} title={copy[goal]} disabled={choose.isPending} onClick={() => choose.mutate(goal)} />)}
        </div>
        <ErrorCallout error={choose.error} />
      </div>
    );
  }
  return (
    <QueryState query={sources}>
      <div className={formClass}><ResultForm sources={sources.data?.sources ?? []} onAdded={done} /></div>
    </QueryState>
  );
}

export function ResultsResult() {
  const { i18n } = useTranslation();
  const sources = useSources();
  const rows = (sources.data?.sources ?? []).filter((row) => row.kind !== 'unknown').slice(0, 3);
  return (
    <QueryState query={sources}>
      <ul className="flex flex-col gap-3">
        {rows.map((row) => {
          const minor = row.revenue_minor > 0 ? row.revenue_minor : row.spent_minor;
          return (
            <li key={row.source} className="flex items-center justify-between gap-4 rounded-2xl border border-border bg-surface p-5 shadow-sm">
              <span className="min-w-0 text-h3 [overflow-wrap:anywhere]">{row.kind === 'channel' ? platformName(row.label) : row.label}</span>
              {minor != null && <span className="shrink-0 text-h3 tabular-nums">{formatMoney(minor, row.currency ?? 'TRY', i18n.language)}</span>}
            </li>
          );
        })}
      </ul>
    </QueryState>
  );
}
