import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import type { Making } from '@/api/showcase';
import { Button, Disclosure, Field, Input, Textarea } from '@/components/ui';

export const EMPTY: Making = {
  problem: '', decisions: [{ asked: '', decided: '' }], stories: [{ wants: '', proof: '' }], out_of_scope: '',
  review: { rules: '', request: '' }, support: '', sources: '',
};

/** What was written, without the rows left empty. */
export const filled = (m: Making): Making => ({ ...m, decisions: m.decisions.filter((d) => d.asked.trim() || d.decided.trim()), stories: m.stories.filter((s) => s.wants.trim() || s.proof.trim()) });

/** How the module was made, which the inspection asks of every one: an agent that made it fills it in over MCP. */
export function MakingFields({ value, onChange, code, defaultOpen }: { value: Making; onChange: (m: Making) => void; code: boolean; defaultOpen: boolean }) {
  const { t } = useTranslation();
  const long = (key: 'problem' | 'scope' | 'rules' | 'request' | 'sources' | 'support', text: string, set: (v: string) => Making) => (
    <Field label={t(`showcase.making.${key}`)}>{({ id }) => <Textarea id={id} rows={2} maxLength={600} value={text} onChange={(e) => onChange(set(e.target.value))} />}</Field>
  );
  const pairs = <K extends string>(list: Record<K, string>[], keys: [K, K], labels: [string, string], put: (l: Record<K, string>[]) => void) => (
    <div className="space-y-3">
      {list.map((row, i) => (
        <div key={i} className="grid gap-3 sm:grid-cols-2">
          {keys.map((k, n) => (
            <Field key={k} label={labels[n]}>{({ id }) => <Input id={id} maxLength={600} value={row[k]} onChange={(e) => put(list.map((r, j) => (j === i ? { ...r, [k]: e.target.value } : r)))} />}</Field>
          ))}
        </div>
      ))}
      <Button type="button" size="sm" variant="ghost" onClick={() => put([...list, { [keys[0]]: '', [keys[1]]: '' } as Record<K, string>])}><Plus className="h-4 w-4" aria-hidden="true" />{t('showcase.making.more')}</Button>
    </div>
  );
  return (
    <Disclosure title={t('showcase.making.title')} defaultOpen={defaultOpen}>
      <div className="space-y-5">
        {long('problem', value.problem, (problem) => ({ ...value, problem }))}
        {pairs(value.decisions, ['asked', 'decided'], [t('showcase.making.asked'), t('showcase.making.decided')], (decisions) => onChange({ ...value, decisions }))}
        {pairs(value.stories, ['wants', 'proof'], [t('showcase.making.wants'), t(code ? 'showcase.making.test' : 'showcase.making.seen')], (stories) => onChange({ ...value, stories }))}
        {long('scope', value.out_of_scope, (out_of_scope) => ({ ...value, out_of_scope }))}
        {long('rules', value.review.rules, (rules) => ({ ...value, review: { ...value.review, rules } }))}
        {long('request', value.review.request, (request) => ({ ...value, review: { ...value.review, request } }))}
        {long('sources', value.sources, (sources) => ({ ...value, sources }))}
        {long('support', value.support, (support) => ({ ...value, support }))}
      </div>
    </Disclosure>
  );
}
