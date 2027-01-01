import { useTranslation } from 'react-i18next';
import type { Inspection, InspectionCheck, Making, Verdict } from '@/api/showcase';
import { Disclosure } from '@/components/ui';

const ORDER: Verdict[] = ['failed', 'look', 'jeetas', 'passed'];

/** What was found, without the field names in brackets that an agent reads. */
const plain = (found: string) => found.replace(/ \[[^\]]*\]/g, '');

function Checks({ of }: { of: InspectionCheck[] }) {
  const { t } = useTranslation();
  return (
    <ul className="divide-y divide-border text-sm">
      {of.map((c) => (
        <li key={c.id} className="space-y-1 py-2 [overflow-wrap:anywhere]">
          <p className="flex flex-wrap items-baseline justify-between gap-x-3"><span className="font-medium">{c.asks}</span><span className="text-caption text-muted-foreground">{t(`showcase.criteria.${c.criteria}`)}</span></p>
          {c.found.map((f) => <p key={f} className="text-muted-foreground">{plain(f)}</p>)}
        </li>
      ))}
    </ul>
  );
}

/** What the automatic inspection found: what has to change first, the rest one tap away. */
export function InspectionList({ of, problems = [] }: { of: Inspection; problems?: string[] }) {
  const { t } = useTranslation();
  const ready = of.passed && !problems.length;
  const group = (v: Verdict) => of.checks.filter((c) => c.verdict === v);
  return (
    <section aria-label={t('showcase.inspection')} role="status" className="space-y-2 rounded-md border border-border p-3">
      <p className="flex flex-wrap items-baseline justify-between gap-x-3 text-sm font-medium">{t(ready ? 'showcase.passes' : 'showcase.fallsShort')}<span className="text-caption font-normal tabular-nums text-muted-foreground">{t('showcase.passedOf', { n: group('passed').length, of: of.checks.length })}</span></p>
      {problems.length > 0 && <ul className="space-y-1 text-sm">{problems.map((p) => <li key={p} className="break-words">{p}</li>)}</ul>}
      {ORDER.map((v) => {
        const all = group(v);
        return all.length > 0 && <Disclosure key={v} defaultOpen={v === 'failed'} title={`${t(`showcase.verdict.${v}`)} (${all.length})`}><Checks of={all} /></Disclosure>;
      })}
    </section>
  );
}

/** How its maker says it was made. */
export function MakingRead({ of }: { of: Making }) {
  const { t } = useTranslation();
  const one = (key: 'problem' | 'decisions' | 'stories' | 'scope' | 'rules' | 'request' | 'sources' | 'support', text: string) => text && <div key={key}><dt className="font-medium">{t(`showcase.making.${key}`)}</dt><dd className="whitespace-pre-wrap text-muted-foreground">{text}</dd></div>;
  return (
    <dl className="space-y-3 text-sm [overflow-wrap:anywhere]">
      {one('problem', of.problem)}
      {one('decisions', of.decisions.map((d) => `${d.asked} ${d.decided}`).join('\n'))}
      {one('stories', of.stories.map((s) => `${s.wants} (${s.proof})`).join('\n'))}
      {one('scope', of.out_of_scope)}
      {one('rules', of.review.rules)}
      {one('request', of.review.request)}
      {one('sources', of.sources)}
      {one('support', of.support)}
    </dl>
  );
}
