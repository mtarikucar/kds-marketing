import type { FormEvent } from 'react';
import { BookOpen, Plus, X } from 'lucide-react';
import { updateCard, type KnowledgeOut } from '@/api/knowledge';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, IconButton, Textarea } from '@/components/ui';
import { useKnowledge, useKnowledgeMutation } from '../knowledge/queries';
import { formClass, Line, type StepProps } from './parts';
import { useGuideWords } from './words';

/** The template cards the steps write (`jt_knowledge`'s keys). */
const CARD: Record<string, string> = { about: 'who_we_are', products: 'products_prices' };
const cardOf = (data: KnowledgeOut | undefined, step: string) => data?.cards.find((c) => c.key === CARD[step]);

interface Row { name: string; price: string }
const NO_ROW: Row = { name: '', price: '' };
function rowsOf(text: string): Row[] {
  try {
    const v = JSON.parse(text) as Row[];
    return Array.isArray(v) && v.length ? v : [NO_ROW];
  } catch { return [NO_ROW]; }
}

export function StrategyStep({ step, draft, done }: StepProps) {
  const copy = useGuideWords();
  const knowledge = useKnowledge();
  const card = cardOf(knowledge.data, step);
  const save = useKnowledgeMutation((body: string) => updateCard(card!.id, { expected_revision: card!.revision, body }), async () => { await done(); });
  const rows = rowsOf(draft.value('products'));
  const setRows = (next: Row[]) => draft.set('products', JSON.stringify(next));
  const body = step === 'about'
    ? draft.value('about').trim()
    : rows.filter((r) => r.name.trim()).map((r) => [r.name.trim(), r.price.trim()].filter(Boolean).join(': ')).join('\n');
  const submit = (e: FormEvent) => { e.preventDefault(); if (body && card && !save.isPending) save.mutate(body); };
  return (
    <form className={formClass} onSubmit={submit}>
      {step === 'about'
        ? <Textarea aria-label={copy.about.label} placeholder={copy.about.hint} rows={6} maxLength={4000} value={draft.value('about')} onChange={(e) => draft.set('about', e.target.value)} />
        : (
          <>
            <ul className="flex flex-col gap-3">
              {rows.map((row, i) => (
                <li key={i} className="flex items-end gap-2">
                  <div className="grid min-w-0 flex-1 grid-cols-[minmax(0,2fr)_minmax(0,1fr)] gap-2">
                    <Line label={copy.products.name} placeholder={i === 0 ? copy.products.nameHint : undefined} maxLength={120} value={row.name} onChange={(e) => setRows(rows.map((r, j) => (j === i ? { ...r, name: e.target.value } : r)))} />
                    <Line label={copy.products.price} placeholder={i === 0 ? copy.products.priceHint : undefined} maxLength={60} value={row.price} onChange={(e) => setRows(rows.map((r, j) => (j === i ? { ...r, price: e.target.value } : r)))} />
                  </div>
                  {rows.length > 1 && <IconButton type="button" variant="ghost" className="h-11 w-11" aria-label={copy.products.remove} onClick={() => setRows(rows.filter((_, j) => j !== i))}><X className="h-4 w-4" aria-hidden="true" /></IconButton>}
                </li>
              ))}
            </ul>
            {rows.length < 20 && <Button type="button" variant="ghost" size="sm" className="self-start" onClick={() => setRows([...rows, NO_ROW])}><Plus className="h-4 w-4" aria-hidden="true" />{copy.products.add}</Button>}
          </>
        )}
      <ErrorCallout error={save.error ?? knowledge.error} />
      <Button type="submit" size="lg" className="self-end" disabled={!body || !card} loading={save.isPending}>{copy.next}</Button>
    </form>
  );
}

/** The two cards as the agents read them. */
export function StrategyResult() {
  const knowledge = useKnowledge();
  return (
    <QueryState query={knowledge}>
      <ul className="grid gap-4 sm:grid-cols-2">
        {Object.keys(CARD).map((step) => cardOf(knowledge.data, step)).map((card) => card && card.body && (
          <li key={card.id} className="rounded-2xl border border-border bg-surface p-5 shadow-sm">
            <p className="mb-2 flex items-center gap-2 text-sm font-semibold"><BookOpen aria-hidden="true" className="h-4 w-4 text-primary" />{card.title}</p>
            <p className="line-clamp-[12] whitespace-pre-line text-sm text-muted-foreground [overflow-wrap:anywhere]">{card.body}</p>
          </li>
        ))}
      </ul>
    </QueryState>
  );
}
