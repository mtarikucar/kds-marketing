import { useId, useRef, useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Plus } from 'lucide-react';
import { giveFlowRecord } from '@/api/flow';
import type { SourceRow } from '@/api/results';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, cn, Input, Sheet, SheetContent, SheetHeader, SheetTitle, toast } from '@/components/ui';
import { flowKey } from '@/lib/flow';
import { minorDigits, parseMinor } from '@/lib/format';
import { platformName } from '@/pages/posts/words';

const TR = {
  open: 'Sonuç ekle', sale: 'Satış', spend: 'Harcama', what: 'Ne ekliyorsun', source: 'Nereden geldi', spentOn: 'Nereye harcandı',
  amount: 'Tutar', spent: 'Harcanan', product: 'Ürün', results: 'Kaç kişi yazdı ya da form doldurdu', save: 'Ekle', saved: 'Eklendi.',
};
const EN: typeof TR = {
  open: 'Add a result', sale: 'Sale', spend: 'Spend', what: 'What you add', source: 'Where it came from', spentOn: 'What it was spent on',
  amount: 'Amount', spent: 'Spent', product: 'Product', results: 'How many wrote or filled in a form', save: 'Add', saved: 'Added.',
};

/** The source's name as the list already holds it: "instagram" typed as "Instagram" stays one row. */
function sameSource(typed: string, sources: readonly SourceRow[]): string {
  const fold = (s: string) => s.trim().toLocaleLowerCase('tr');
  const known = sources.find((s) => s.kind === 'channel' && (fold(s.label) === fold(typed) || fold(platformName(s.label)) === fold(typed)));
  return known?.label ?? typed.trim();
}

/**
 * A sale or a spend written by a person: with no other module installed the numbers come from here
 * (owner 2026-12-22: every module works without another). It lands beside the measured ones, under
 * the source it names.
 */
export function ResultForm({ sources, onAdded }: { sources: readonly SourceRow[]; onAdded: () => unknown }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? EN : TR;
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const list = useId();
  const [kind, setKind] = useState<'sale' | 'spend'>('sale');
  const [source, setSource] = useState('');
  const [amount, setAmount] = useState('');
  const [product, setProduct] = useState('');
  const [results, setResults] = useState('');
  // One key per form: a second press answers the same record.
  const key = useRef(crypto.randomUUID());
  const currency = sources.find((s) => s.currency)?.currency ?? 'TRY';
  const minor = parseMinor(amount, minorDigits(currency), i18n.language);
  const count = results.trim() ? Number(results.trim()) : 0;
  const ready = !!source.trim() && minor !== null && minor > 0 && (kind === 'sale' || (Number.isInteger(count) && count >= 0));
  const save = useMutation({
    mutationFn: () => {
      const channel = sameSource(source, sources);
      const name = platformName(channel);
      return giveFlowRecord(kind === 'sale'
        ? { module_id: 'results', kind: 'sale', title: product.trim() || `${copy.sale} · ${name}`, request_key: key.current,
          data: { amount_minor: minor, currency, channel, ...(product.trim() ? { product: product.trim() } : {}) } }
        : { module_id: 'results', kind: 'result', title: `${copy.spend} · ${name}`, request_key: key.current,
          data: { channel, metrics: { spent_minor: minor, currency, results: count } } });
    },
    onSuccess: async () => {
      key.current = crypto.randomUUID();
      setAmount(''); setProduct(''); setResults('');
      toast.success(copy.saved);
      await Promise.all([
        client.invalidateQueries({ queryKey: ['results-compare', workspaceId] }),
        client.invalidateQueries({ queryKey: ['flow-records', workspaceId] }),
        client.invalidateQueries({ queryKey: flowKey(workspaceId) }),
      ]);
      await onAdded();
    },
  });
  const submit = (e: FormEvent) => { e.preventDefault(); if (ready && !save.isPending) save.mutate(); };
  const field = (label: string, value: string, set: (v: string) => void, extra: React.ComponentProps<typeof Input> = {}) => (
    <label className="block space-y-1 text-sm">
      <span className="font-medium">{label}</span>
      <Input value={value} onChange={(e) => set(e.target.value)} autoComplete="off" {...extra} />
    </label>
  );
  return (
    <form className="space-y-4" onSubmit={submit}>
      <div role="radiogroup" aria-label={copy.what} className="flex gap-1">
        {(['sale', 'spend'] as const).map((k) => (
          <button key={k} type="button" role="radio" aria-checked={kind === k} onClick={() => setKind(k)}
            className={cn('rounded-full px-4 py-1.5 text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
              kind === k ? 'bg-primary text-primary-foreground' : 'bg-surface-muted text-muted-foreground hover:text-foreground')}>
            {copy[k]}
          </button>
        ))}
      </div>
      {field(kind === 'sale' ? copy.source : copy.spentOn, source, setSource, { required: true, maxLength: 80, list })}
      <datalist id={list}>{sources.filter((s) => s.kind === 'channel').map((s) => <option key={s.source} value={platformName(s.label)} />)}</datalist>
      {field(`${kind === 'sale' ? copy.amount : copy.spent} (${currency})`, amount, setAmount, { required: true, inputMode: 'decimal' })}
      {kind === 'sale'
        ? field(copy.product, product, setProduct, { maxLength: 200 })
        : field(copy.results, results, setResults, { inputMode: 'numeric' })}
      <ErrorCallout error={save.error} />
      <Button type="submit" className="w-full" loading={save.isPending} disabled={!ready}>{copy.save}</Button>
    </form>
  );
}

/** The form behind the page's own button. */
export function AddResult({ sources }: { sources: readonly SourceRow[] }) {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? EN : TR;
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}><Plus aria-hidden="true" className="h-4 w-4" />{copy.open}</Button>
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetContent side="right" className="w-full overflow-y-auto sm:max-w-md">
          <SheetHeader><SheetTitle>{copy.open}</SheetTitle></SheetHeader>
          <ResultForm sources={sources} onAdded={() => setOpen(false)} />
        </SheetContent>
      </Sheet>
    </>
  );
}
