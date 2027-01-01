import { KeepForm } from '@/lib/keepForm';
import { useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { LockKeyhole, Send } from 'lucide-react';
import { checkOffer, sendOffer, type OfferInput, type OwnOffer, type Pricing, type Showcase } from '@/api/showcase';
import { QueryState } from '@/components/QueryState';
import { Button, Callout, Checkbox, Field, Input, SegmentedControl, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Textarea, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { minorDigits, minorToInput, parseMinor } from '@/lib/format';
import { MakerAnswers, answered, complete, type Given } from '@/pages/quality/MakerAnswers';
import { useModuleQuality } from '@/pages/quality/Quality';
import { InspectionList } from './Inspection';
import { EMPTY, MakingFields, filled } from './MakingFields';
import { useDeal } from './shared';

/** Sending a module to the showcase: how it reads there and how it is given. An offer whose own module is gone goes on under one of `choices`. */
export function OfferForm({ data, choices, before, onDone }: { data: Showcase; choices: { id: string; name: string; text: string }[]; before?: OwnOffer; onDone: () => void }) {
  const { t } = useTranslation();
  const [module, setModule] = useState(choices[0]);
  const [title, setTitle] = useState(before?.title ?? module.name);
  const [summary, setSummary] = useState(before?.summary ?? module.text.slice(0, 600));
  const [kind, setKind] = useState<Pricing['kind']>(before?.pricing.kind ?? 'free');
  const [price, setPrice] = useState(before?.pricing.kind === 'price' ? minorToInput(before.pricing.price_minor, minorDigits('TRY')) : '');
  const [note, setNote] = useState('');
  const send = useDeal((body: OfferInput) => sendOffer(body), (o) => t(o.state === 'listed' ? 'showcase.sentListed' : 'showcase.sent'), onDone);
  const minor = parseMinor(price, minorDigits('TRY'));
  const pricing: Pricing | null = kind !== 'price' ? { kind } : minor ? { kind, price_minor: minor } : null;
  const code = data.code_modules.includes(module.id);
  const [read, setRead] = useState(false);
  const [health, setHealth] = useState<'' | 'yes' | 'no'>('');
  // The last version's answers, over them the module's own, over them what is typed here.
  const asked = useModuleQuality(module.id);
  const questions = (asked.data?.answers ?? []).filter((a) => a.by === 'maker');
  const [typed, setTyped] = useState<Given>({});
  const stood = Object.fromEntries(questions.flatMap((q) => (q.state ? [[q.question, { state: q.state, why: q.why ?? '' }]] : [])));
  const given: Given = { ...before?.answers, ...stood, ...typed };
  const said = asked.data ? complete(questions, given) : null;
  const [making, setMaking] = useState(before?.making ?? EMPTY);
  const body = {
    module_id: module.id, ...(before ? { offer_id: before.offer_id } : {}), title: title.trim(), summary: summary.trim(), note: note.trim(), making: filled(making),
    answers: answered(questions, given), ...(code && health ? { health_records: health === 'yes' } : {}),
  };
  const check = useMutation({ mutationFn: checkOffer, onError: (e) => { toast.error(errorMessage(t, e)); } });
  // What was found says nothing of what was typed since.
  const found = JSON.stringify(check.variables) === JSON.stringify(body) ? check.data : undefined;
  const ready = !!said && !!title.trim() && !!summary.trim() && !!pricing && (!code || (read && !!health));
  return (
    <KeepForm
      className="flex flex-col gap-5"
      onSubmit={(e) => {
        e.preventDefault();
        if (!ready || !pricing) return;
        // What falls short stays here, with what it lacks beside it.
        check.mutate(body, { onSuccess: (seen) => { if (seen.ready) send.mutate({ ...body, pricing, ...(code ? { code_is_read: true } : {}) }); } });
      }}
    >
      {module.id !== before?.module_id && before && (
        <div className="space-y-1.5">
          <span className="text-sm font-medium">{t('showcase.module')}</span>
          <Select value={module.id} onValueChange={(id) => { setModule(choices.find((c) => c.id === id) ?? module); setTyped({}); }}>
            <SelectTrigger aria-label={t('showcase.module')}><SelectValue /></SelectTrigger>
            <SelectContent>{choices.map((c) => <SelectItem key={c.id} value={c.id}>{c.name}</SelectItem>)}</SelectContent>
          </Select>
        </div>
      )}
      <Field label={t('showcase.offerTitle')}>{({ id }) => <Input id={id} maxLength={120} value={title} onChange={(e) => setTitle(e.target.value)} />}</Field>
      <Field label={t('showcase.offerSummary')} hint={t('showcase.offerPublic')}>{({ id, describedBy }) => <Textarea id={id} aria-describedby={describedBy} rows={3} maxLength={600} value={summary} onChange={(e) => setSummary(e.target.value)} />}</Field>
      <div className="space-y-1.5">
        <span className="block text-sm font-medium">{t('showcase.pricing')}</span>
        <SegmentedControl aria-label={t('showcase.pricing')} value={kind} onChange={setKind} options={[{ value: 'free', label: t('showcase.free') }, { value: 'quote', label: t('showcase.byQuote') }, ...(data.prices_open ? [{ value: 'price' as const, label: t('showcase.fixedPrice') }] : [])]} />
      </div>
      {kind === 'price' && <Field label={t('showcase.price')} hint={t('showcase.shareHint')}>{({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} inputMode="decimal" value={price} onChange={(e) => setPrice(e.target.value)} />}</Field>}
      {before && <Field label={t('showcase.noteLabel')}>{({ id }) => <Input id={id} maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} />}</Field>}
      <dl className="grid gap-3 rounded-lg bg-surface-muted p-4 text-sm sm:grid-cols-2">
        <div><dt className="flex items-center gap-1.5 font-medium"><Send className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{t('showcase.goesOut')}</dt><dd className="mt-1 text-muted-foreground">{t(code ? 'showcase.goesOutCode' : 'showcase.goesOutList')}</dd></div>
        <div><dt className="flex items-center gap-1.5 font-medium"><LockKeyhole className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{t('showcase.staysHere')}</dt><dd className="mt-1 text-muted-foreground">{t('showcase.staysHereList')}</dd></div>
      </dl>
      <QueryState query={asked}><MakerAnswers questions={questions} given={given} onChange={(question, answer) => setTyped((old) => ({ ...old, [question]: answer }))} /></QueryState>
      <MakingFields value={making} onChange={setMaking} code={code} defaultOpen={!before?.making} />
      {code && (
        <div className="space-y-1.5">
          <span className="block text-sm font-medium">{t('showcase.asksHealth')}</span>
          <SegmentedControl aria-label={t('showcase.asksHealth')} value={health} onChange={setHealth} options={[{ value: 'yes', label: t('showcase.yes') }, { value: 'no', label: t('showcase.no') }]} />
          {health === 'yes' && <p className="text-caption text-muted-foreground">{t('showcase.healthStays')}</p>}
        </div>
      )}
      {code && !data.seller_known && <Callout tone="info">{t('showcase.sellerFirst')}</Callout>}
      {code && <label className="flex items-start gap-2 text-sm"><Checkbox className="mt-0.5" checked={read} onCheckedChange={(v) => setRead(v === true)} /><span>{t('showcase.codeIsRead')}</span></label>}
      {found && <InspectionList of={found.inspection} problems={found.problems} />}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" loading={send.isPending || check.isPending} disabled={!ready}>{t('showcase.send')}</Button>
        <Button type="button" variant="outline" disabled={check.isPending || send.isPending} onClick={() => check.mutate(body)}>{t('showcase.check')}</Button>
      </div>
    </KeepForm>
  );
}
