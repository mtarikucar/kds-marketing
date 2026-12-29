import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { BadgeCheck, Check } from 'lucide-react';
import { getReviews, reviewOffer, type ShowcaseReview } from '@/api/showcase';
import { QueryState } from '@/components/QueryState';
import { Button, Disclosure, EmptyState, Field, Input } from '@/components/ui';
import { requirementLabel } from '@/lib/requirements';
import { Touches } from '@/pages/own/OwnProposal';
import { AllSales } from './Orders';
import { Kinds, PriceBadge, Steps, useDeal } from './shared';

/** A version in full, and the reviewer's yes or no to it; `shown`: it is on the showcase already. */
function ReviewCard({ review, shown }: { review: ShowcaseReview; shown?: boolean }) {
  const { t, i18n } = useTranslation();
  const or = i18n.language.startsWith('tr') ? 'veya' : 'or';
  const [refusing, setRefusing] = useState(false);
  const [reason, setReason] = useState('');
  const answer = useDeal(
    (list: boolean) => reviewOffer(review.offer_id, { version: review.version, list, ...(list ? {} : { reason: reason.trim() }) }).then(() => list),
    (list) => t(list ? 'showcase.listed' : shown ? 'showcase.takenOff' : 'showcase.refusedDone'),
  );
  const { blueprint: b } = review;
  return (
    <li className="space-y-4 rounded-lg border border-border bg-surface p-4">
      <div className="space-y-1.5">
        <p className="flex flex-wrap items-center gap-2"><span className="min-w-0 break-words font-medium">{review.title}</span><PriceBadge pricing={review.pricing} /></p>
        <p className="text-caption text-muted-foreground">{review.seller} · {shown ? t('showcase.version', { n: review.version }) : review.listed_version ? t('showcase.replaces', { n: review.listed_version }) : t('showcase.firstVersion')}</p>
        <p className="break-words text-sm">{review.summary}</p>
        {review.note && <p className="break-words text-sm text-muted-foreground">{review.note}</p>}
      </div>
      <Disclosure title={t('showcase.steps')} defaultOpen={!shown}>
        {b.name !== review.title && <p className="pb-2 text-sm text-muted-foreground">{t('showcase.nameHere', { name: b.name })}</p>}
        {b.description && b.description !== review.summary && <p className="whitespace-pre-wrap break-words pb-2 text-sm">{b.description}</p>}
        <Steps steps={b.workflow} />
        {b.requirements.length > 0 && <p className="pt-2 text-caption text-muted-foreground">{t('showcase.needs')}: {b.requirements.map((r) => requirementLabel(t, r, or)).join(', ')}</p>}
        <div className="pt-3"><Kinds consumes={b.consumes ?? []} produces={b.produces ?? []} /></div>
        {(b.formats ?? []).map((f) => <p key={f.kind} className="pt-2 text-caption text-muted-foreground">{f.fields.map((x) => x.about || x.name).join(', ')}</p>)}
      </Disclosure>
      <Touches touches={review.touches} />
      {review.code && review.code.does.length > 0 && <ul className="text-sm leading-6">{review.code.does.map((d) => <li key={d} className="break-words">{d}</li>)}</ul>}
      {review.code && ([['code', review.code.code], ['tests', review.code.tests]] as const).map(([part, text]) => (
        <Disclosure key={part} title={t(`showcase.${part}`)}>
          <pre className="max-h-96 overflow-auto rounded-md bg-surface-muted p-3 font-mono text-xs leading-5">{text}</pre>
        </Disclosure>
      ))}
      {refusing ? (
        <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); if (reason.trim()) answer.mutate(false); }}>
          <Field label={t(shown ? 'showcase.takeOffWhy' : 'showcase.refuseWhy')}>{({ id }) => <Input id={id} maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} />}</Field>
          <div className="flex gap-2">
            <Button type="submit" size="sm" variant="destructive" disabled={!reason.trim() || answer.isPending}>{t(shown ? 'showcase.takeOff' : 'showcase.refuse')}</Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setRefusing(false)}>{t('common.cancel')}</Button>
          </div>
        </form>
      ) : (
        <div className="flex flex-wrap gap-2">
          {!shown && <Button size="sm" loading={answer.isPending} onClick={() => answer.mutate(true)}><Check className="h-4 w-4" aria-hidden="true" />{t('showcase.list')}</Button>}
          <Button size="sm" variant="ghost" disabled={answer.isPending} onClick={() => setRefusing(true)}>{t(shown ? 'showcase.takeOff' : 'showcase.refuse')}</Button>
        </div>
      )}
    </li>
  );
}

/** What waits for the showcase's reviewer. */
export function Reviews() {
  const { t } = useTranslation();
  const reviews = useQuery({ queryKey: ['showcase', 'reviews'], queryFn: getReviews });
  return (
    <QueryState query={reviews}>
      {reviews.data && (
        <div className="space-y-6">
          {reviews.data.waiting.length === 0
            ? <EmptyState icon={<BadgeCheck className="h-8 w-8" />} title={t('showcase.emptyReviews')} />
            : <ul className="space-y-3">{reviews.data.waiting.map((r) => <ReviewCard key={`${r.offer_id}:${r.version}`} review={r} />)}</ul>}
          {reviews.data.listed.length > 0 && (
            <section aria-label={t('showcase.onShow')} className="space-y-3">
              <h2 className="text-base font-medium">{t('showcase.onShow')}</h2>
              <ul className="space-y-3">{reviews.data.listed.map((r) => <ReviewCard key={r.offer_id} review={r} shown />)}</ul>
            </section>
          )}
          <AllSales orders={reviews.data.sales} />
        </div>
      )}
    </QueryState>
  );
}
